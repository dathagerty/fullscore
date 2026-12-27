use perform::{Colour, Manner, Note, Performance, Weight};
use score::*;

fn f(n: i64, d: i64) -> Frac {
    Frac::new(n, d)
}
fn staff(part: usize) -> StaffId {
    StaffId { part, staff: 0 }
}
fn loc(part: usize, measure: usize, at: Frac) -> Loc {
    Loc { staff: staff(part), measure, voice: 0, at }
}
fn blank(ids: &[&str], measures: usize) -> Document {
    let mut doc = Document::new(Score::new("", ids.iter().map(|i| instrument(i).unwrap()).collect(), measures, TimeSig::new(4, 4), Key::new(0)));
    // One second to a quarter note, so that seconds can be read off as beats.
    doc.edit(|t| t.set_info(0, |i| i.tempo = Some(Tempo { text: String::new(), quarters: 60.0 })));
    doc
}
fn write(doc: &mut Document, part: usize, notes: &[(&str, &str)]) {
    let mut at = loc(part, 0, Frac::ZERO);
    doc.edit(|t| {
        for (pitch, dur) in notes {
            let pitches: Vec<Pitch> = pitch.split_whitespace().map(|p| p.parse().unwrap()).collect();
            at = t.enter(at, dur.parse().unwrap(), &pitches).unwrap_or(at);
        }
    });
}
fn mark(doc: &mut Document, part: usize, measure: usize, at: Frac, kind: DirectionKind) {
    doc.edit(|t| t.add_direction(staff(part), measure, Direction::new(at, kind)));
}
fn words(s: &str) -> DirectionKind {
    DirectionKind::Technique(s.into())
}
fn starts(p: &Performance) -> Vec<f64> {
    p.notes.iter().map(|n| (n.start * 1000.0).round() / 1000.0).collect()
}
fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn notes_fall_where_the_tempo_puts_them() {
    let mut doc = blank(&["flute"], 3);
    write(&mut doc, 0, &[("C5", "1/4"), ("D5", "1/4"), ("E5", "1/2"), ("F5", "1/1"), ("G5", "1/1")]);
    doc.edit(|t| t.set_info(1, |i| i.tempo = Some(Tempo { text: "Doppio".into(), quarters: 120.0 })));
    let p = Performance::new(doc.score());
    assert_eq!(starts(&p), [0.0, 1.0, 2.0, 4.0, 6.0]);
    assert_eq!(p.notes[0].key, 72);
    assert!(close(p.clock.length(), 8.0));
    // And back again.
    assert_eq!(p.clock.place(5.0), (1, 0.5));
    assert_eq!(p.clock.place(0.0), (0, 0.0));
    assert_eq!(p.clock.place(99.0), (2, 1.0));
    assert!(close(p.clock.seconds_at(1, f(1, 2)), 5.0));
}

#[test]
fn a_fermata_holds_everyone_once() {
    let mut doc = blank(&["flute", "oboe"], 2);
    for part in 0..2 {
        write(&mut doc, part, &[("C5", "1/2"), ("C5", "1/2"), ("C5", "1/1")]);
        doc.edit(|t| t.toggle_articulation(loc(part, 0, f(1, 2)), Articulation::Fermata));
    }
    let p = Performance::new(doc.score());
    assert_eq!(starts(&p), [0.0, 0.0, 2.0, 2.0, 6.0, 6.0]);
}

#[test]
fn ties_make_one_note_and_slurs_join_two() {
    let mut doc = blank(&["flute"], 2);
    write(&mut doc, 0, &[("C5", "1/2"), ("C5", "1/2"), ("C5 E5", "1/2"), ("D5", "1/2")]);
    doc.edit(|t| {
        t.toggle_tie(loc(0, 0, f(0, 1)), "C5".parse().unwrap());
        t.toggle_tie(loc(0, 0, f(1, 2)), "C5".parse().unwrap());
    });
    let p = Performance::new(doc.score());
    assert_eq!(starts(&p), [0.0, 4.0, 6.0]);
    let end = |p: &Performance, i: usize| p.notes[i].end;
    assert!(end(&p, 0) > 5.9 && end(&p, 0) < 6.0, "a breath before the next note");
    doc.edit(|t| t.toggle_slur(loc(0, 1, f(0, 1)), loc(0, 1, f(1, 2))));
    let p = Performance::new(doc.score());
    assert!(end(&p, 1) > 6.0, "slurred notes overlap");
    assert!(end(&p, 2) < 8.0);
    doc.edit(|t| t.toggle_articulation(loc(0, 1, f(1, 2)), Articulation::Staccato));
    assert!(close(end(&Performance::new(doc.score()), 2), 7.0));
}

#[test]
fn hairpins_lead_to_the_next_dynamic() {
    let mut doc = blank(&["flute"], 4);
    write(&mut doc, 0, &[("C5", "1/1"), ("C5", "1/1"), ("C5", "1/1"), ("C5", "1/1")]);
    doc.edit(|t| {
        t.set_dynamic(loc(0, 0, Frac::ZERO), Some(Dynamic::P));
        t.set_dynamic(loc(0, 1, Frac::ZERO), Some(Dynamic::F));
    });
    mark(&mut doc, 0, 0, f(1, 4), DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: f(1, 2) });
    mark(&mut doc, 0, 2, Frac::ZERO, DirectionKind::Hairpin { words: None, shape: Hairpin::Diminuendo, len: f(1, 1) });
    let p = Performance::new(doc.score());
    let at = |s| p.tracks[0].level.at(s);
    let (soft, loud) = (at(0.5), at(5.0));
    assert!(soft < 60.0 && loud > 90.0);
    assert_eq!(at(1.0), soft);
    assert!((at(2.0) - (soft + loud) / 2.0).abs() < 0.01);
    assert_eq!((at(3.0), at(4.0)), (loud, loud));
    // With nowhere marked to go, it goes some way and stays there.
    assert!(at(12.0) < loud && at(12.0) > soft);
    assert_eq!(at(15.0), at(12.0));
}

#[test]
fn a_written_cresc_lasts_until_the_next_dynamic() {
    let mut doc = blank(&["flute"], 3);
    write(&mut doc, 0, &[("C5", "1/1"), ("C5", "1/1"), ("C5", "1/1")]);
    doc.edit(|t| {
        t.set_dynamic(loc(0, 0, Frac::ZERO), Some(Dynamic::P));
        t.set_dynamic(loc(0, 2, Frac::ZERO), Some(Dynamic::Ff));
    });
    mark(&mut doc, 0, 0, f(0, 1), DirectionKind::Expression("poco a poco cresc.".into()));
    let p = Performance::new(doc.score());
    let at = |s| p.tracks[0].level.at(s);
    assert!((at(4.0) - (at(0.0) + at(8.0)) / 2.0).abs() < 0.01);
}

#[test]
fn sudden_accents_pass_and_forte_piano_drops() {
    let mut doc = blank(&["flute"], 1);
    write(&mut doc, 0, &[("C5", "1/4"), ("C5", "1/4"), ("C5", "1/4"), ("C5", "1/4")]);
    doc.edit(|t| {
        t.set_dynamic(loc(0, 0, f(0, 1)), Some(Dynamic::P));
        t.set_dynamic(loc(0, 0, f(1, 4)), Some(Dynamic::Sfz));
        t.set_dynamic(loc(0, 0, f(1, 2)), Some(Dynamic::Fp));
    });
    let p = Performance::new(doc.score());
    let accents: Vec<bool> = p.notes.iter().map(|n| n.accent > 0.0).collect();
    assert_eq!(accents, [false, true, false, false]);
    let at = |s| p.tracks[0].level.at(s);
    assert_eq!(at(0.5), at(1.5));
    assert!(at(2.05) > 90.0);
    assert_eq!(at(2.5), at(0.5));
}

#[test]
fn under_a_phrase_mark_each_slur_still_ends() {
    let mut doc = blank(&["violin"], 1);
    write(&mut doc, 0, &[("C5", "1/4"), ("D5", "1/4"), ("E5", "1/4"), ("F5", "1/4")]);
    doc.edit(|t| {
        t.toggle_slur(loc(0, 0, f(0, 1)), loc(0, 0, f(1, 4)));
        t.toggle_slur(loc(0, 0, f(0, 1)), loc(0, 0, f(3, 4)));
    });
    let p = Performance::new(doc.score());
    let joined: Vec<bool> = p.notes.windows(2).map(|n| n[0].end > n[1].start).collect();
    assert_eq!(joined, [true, false, true]);
}

#[test]
fn a_held_note_changes_loudness_on_a_later_beat() {
    let mut doc = blank(&["flute"], 2);
    write(&mut doc, 0, &[("C5", "1/1"), ("C5", "1/1")]);
    doc.edit(|t| { t.set_dynamic(loc(0, 0, f(0, 1)), Some(Dynamic::F)); });
    mark(&mut doc, 0, 0, f(1, 2), DirectionKind::Dynamic(Dynamic::Pp));
    mark(&mut doc, 0, 1, f(0, 1), DirectionKind::Hairpin { words: None, shape: Hairpin::Diminuendo, len: f(3, 4) });
    mark(&mut doc, 0, 1, f(3, 4), DirectionKind::Dynamic(Dynamic::N));
    let p = Performance::new(doc.score());
    let at = |s| p.tracks[0].level.at(s);
    assert!(at(1.0) > 80.0 && at(3.0) < 40.0);
    assert!(at(5.5) < at(4.0) && at(5.5) > at(7.5));
    assert!(at(7.5) < 10.0, "down to nothing");
}

#[test]
fn strings_change_manner_when_told() {
    let mut doc = blank(&["violin", "double-bass", "trumpet-bb"], 1);
    for part in 0..3 {
        write(&mut doc, part, &[("C4", "1/4"), ("C4", "1/4"), ("C4", "1/4"), ("C4", "1/4")]);
    }
    for (part, at, text) in [(0, 1, "pizz."), (0, 2, "arco"), (0, 3, "Solo"), (2, 1, "con sord."), (2, 2, "senza sord.")] {
        mark(&mut doc, part, 0, f(at, 4), words(text));
    }
    let p = Performance::new(doc.score());
    let manners = |track| p.notes.iter().filter(|n| n.track == track).map(|n| n.manner).collect::<Vec<_>>();
    assert_eq!(manners(0), [Manner::Section, Manner::Pizzicato, Manner::Section, Manner::Solo]);
    assert_eq!(manners(1), [Manner::Section; 4]);
    assert_eq!(manners(2), [Manner::Solo; 4]);
    let colours = |p: &Performance, track| p.notes.iter().filter(|n| n.track == track).map(|n| n.colour).collect::<Vec<_>>();
    assert_eq!(colours(&p, 2), [Colour::Plain, Colour::Muted, Colour::Plain, Colour::Plain]);
    for (part, at, text) in [(1, 0, "sul pont."), (1, 1, "con sord."), (1, 2, "mutes off, sul tasto"), (1, 3, "ord.")] {
        mark(&mut doc, part, 0, f(at, 4), words(text));
    }
    assert_eq!(colours(&Performance::new(doc.score()), 1), [Colour::Bridge, Colour::Muted, Colour::Fingerboard, Colour::Plain]);
    // A quartet has one player to a part.
    let mut doc = blank(&["violin", "violin", "viola", "cello"], 1);
    write(&mut doc, 1, &[("C4", "1/1")]);
    let p = Performance::new(doc.score());
    assert_eq!((p.notes[0].manner, p.tracks[1].desk), (Manner::Solo, 1));
}

#[test]
fn tremolos_repeat_alternate_or_shimmer() {
    let mut doc = blank(&["violin", "double-bass", "timpani", "flute"], 1);
    write(&mut doc, 0, &[("C4", "1/2"), ("C4", "1/2")]);
    write(&mut doc, 2, &[("C3", "1/1")]);
    write(&mut doc, 3, &[("C5", "1/2"), ("E5", "1/2")]);
    doc.edit(|t| {
        t.set_tremolo(loc(0, 0, f(0, 1)), 1);
        t.set_tremolo(loc(0, 0, f(1, 2)), 3);
        t.set_tremolo(loc(2, 0, f(0, 1)), 3);
        assert!(t.join_tremolo(loc(3, 0, f(0, 1)), 2));
    });
    let p = Performance::new(doc.score());
    let of = |track| p.notes.iter().filter(|n| n.track == track).collect::<Vec<&Note>>();
    // One stroke: plain eighths. Three: a single shimmering sound.
    let v = of(0);
    assert_eq!(v.iter().map(|n| n.start).collect::<Vec<_>>(), [0.0, 0.5, 1.0, 1.5, 2.0]);
    assert_eq!((v[0].manner, v[4].manner), (Manner::Section, Manner::Tremolo));
    // A roll fills the measure evenly, no faster than can be told apart.
    let roll = of(2);
    assert!(roll.len() > 40 && roll.iter().all(|n| n.end <= 4.0 + 1e-9 && n.end - n.start > 0.05));
    // Sixteenths from side to side, ending on the second note.
    let keys: Vec<u8> = of(3).iter().map(|n| n.key).collect();
    assert_eq!(keys.len(), 16);
    assert!(keys.chunks(2).all(|c| c == [72, 76]));
}

#[test]
fn the_demo_is_played_in_full() {
    let p = Performance::new(&demo());
    assert_eq!(p.tracks.len(), demo().staff_ids().count());
    assert!(p.notes.len() > 400);
    assert!(p.notes.iter().all(|n| n.end > n.start && n.start >= 0.0));
    assert!(p.notes.is_sorted_by(|a, b| a.start <= b.start));
    // Violins bowed, plucked cellos, tremolo seconds.
    for m in [Manner::Section, Manner::Pizzicato, Manner::Tremolo] {
        assert!(p.notes.iter().any(|n| n.manner == m), "{m:?}");
    }
}

#[test]
fn a_repeat_is_played_again_as_it_was() {
    let mut doc = blank(&["violin", "double-bass"], 4);
    write(&mut doc, 0, &[("C5", "1/1"), ("D5", "1/1"), ("E5", "1/1"), ("F5", "1/1")]);
    doc.edit(|t| {
        t.set_dynamic(loc(0, 0, f(0, 1)), Some(Dynamic::P));
        t.set_dynamic(loc(0, 2, f(0, 1)), Some(Dynamic::Ff));
        t.repeat(1..3);
        t.set_info(2, |i| i.tempo = Some(Tempo { text: "Presto".into(), quarters: 240.0 }));
    });
    mark(&mut doc, 0, 2, f(0, 1), words("pizz."));
    let p = Performance::new(doc.score());
    assert_eq!(p.order, [0, 1, 2, 1, 2, 3]);
    // Measures 1 and 2 take four seconds and 3 and 4 one, each time.
    assert_eq!(starts(&p), [0.0, 4.0, 8.0, 9.0, 13.0, 14.0]);
    let notes: Vec<_> = p.notes.iter().map(|n| (n.key, n.manner, p.tracks[0].level.at(n.start + 0.01).round())).collect();
    use Manner::*;
    let (soft, loud) = ((74, Section, 50.0), (76, Pizzicato, 111.0));
    assert_eq!(notes, [(72, Section, 50.0), soft, loud, soft, loud, (77, Pizzicato, 111.0)]);
    // The playing position is a place in the score, and playing starts the first time round.
    assert_eq!(p.place(11.0), (1, 0.5));
    assert_eq!(p.first(2, f(0, 1)), Some(8.0));
    assert_eq!(p.first(3, f(1, 2)), Some(14.5));
}

#[test]
fn ties_and_slurs_follow_the_order_of_playing() {
    let mut doc = blank(&["flute"], 4);
    write(&mut doc, 0, &[("C5", "1/1"), ("D5", "1/1"), ("D5", "1/1"), ("D5", "1/1")]);
    doc.edit(|t| {
        t.toggle_tie(loc(0, 1, f(0, 1)), "D5".parse().unwrap());
        t.toggle_slur(loc(0, 0, f(0, 1)), loc(0, 2, f(0, 1)));
        t.set_ending(2..3, &[1]);
        t.set_ending(3..4, &[2]);
    });
    let p = Performance::new(doc.score());
    assert_eq!(p.order, [0, 1, 2, 0, 1, 3]);
    // The tie leads into both endings.
    assert_eq!(starts(&p), [0.0, 4.0, 12.0, 16.0]);
    assert!(p.notes[0].end > 4.0, "slurred");
    assert!(p.notes[3].end < 24.0, "the slur ends in the other ending");
}

#[test]
fn a_hairpin_does_not_run_on_after_a_repeat() {
    let mut doc = blank(&["flute"], 3);
    write(&mut doc, 0, &[("C5", "1/1"), ("D5", "1/1"), ("E5", "1/1")]);
    doc.edit(|t| {
        t.set_dynamic(loc(0, 0, f(0, 1)), Some(Dynamic::P));
        t.repeat(0..2);
    });
    mark(&mut doc, 0, 1, f(0, 1), DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: f(2, 1) });
    let p = Performance::new(doc.score());
    let at = |s: f64| p.tracks[0].level.at(s).round();
    assert_eq!([at(3.0), at(4.0), at(8.5), at(11.9), at(12.0)], [50.0; 5]);
    assert!(at(7.9) > 65.0);
    assert!(at(16.5) > at(15.0), "the second time it goes all the way");
}

fn graces(doc: &mut Document, l: Loc, after: bool, slash: bool, dur: &str, pitches: &[&str]) {
    let dur: Dur = dur.parse().unwrap();
    let notes = pitches.iter().map(|p| Grace::new(dur, [p.parse().unwrap()])).collect();
    assert!(doc.edit(|t| t.set_graces(l, after, |g| *g = Graces { notes, slash, slur: false })));
}

#[test]
fn quick_graces_come_before_the_beat_and_an_appoggiatura_falls_on_it() {
    let mut doc = blank(&["flute"], 1);
    write(&mut doc, 0, &[("C5", "1/4"), ("D5", "1/4"), ("E5", "1/4"), ("F5", "1/4")]);
    graces(&mut doc, loc(0, 0, f(1, 4)), false, true, "1/8", &["B4"]);
    graces(&mut doc, loc(0, 0, f(1, 2)), false, false, "1/8", &["F5"]);
    graces(&mut doc, loc(0, 0, f(3, 4)), false, false, "1/16", &["D5", "E5"]);
    graces(&mut doc, loc(0, 0, f(3, 4)), true, false, "1/16", &["E5", "F5"]);
    let p = Performance::new(doc.score());
    assert_eq!(starts(&p), [0.0, 0.91, 1.0, 2.0, 2.5, 2.82, 2.91, 3.0, 3.82, 3.91]);
    let keys: Vec<u8> = p.notes.iter().map(|n| n.key).collect();
    assert_eq!(keys, [72, 71, 74, 77, 76, 74, 76, 77, 76, 77]);
    // Each lets go in time for the next, and the beats have not moved.
    assert!(p.notes.windows(2).all(|w| w[0].end <= w[1].start + 1e-9), "{:?}", p.notes);
    assert!(close(p.clock.length(), 4.0));
}

#[test]
fn graces_find_time_wherever_they_are() {
    // At the very start they take it from their note, and never more than half.
    let mut doc = blank(&["flute"], 3);
    write(&mut doc, 0, &[("C5", "1/16"), ("D5", "1/16")]);
    graces(&mut doc, loc(0, 0, Frac::ZERO), false, false, "1/16", &["A4", "B4"]);
    graces(&mut doc, loc(0, 0, f(1, 16)), false, false, "1/16", &["A4", "B4"]);
    let p = Performance::new(doc.score());
    assert_eq!(starts(&p), [0.0, 0.063, 0.125, 0.188, 0.219, 0.25]);

    // After an empty measure they come before the barline.
    let mut doc = blank(&["flute"], 2);
    doc.edit(|t| t.enter(loc(0, 1, Frac::ZERO), "1/1".parse().unwrap(), &["C5".parse().unwrap()]));
    graces(&mut doc, loc(0, 1, Frac::ZERO), false, true, "1/8", &["B4"]);
    assert_eq!(starts(&Performance::new(doc.score())), [3.91, 4.0]);
}

#[test]
fn a_grace_is_as_loud_as_the_note_it_leads_to() {
    let mut doc = blank(&["flute"], 1);
    write(&mut doc, 0, &[("C5", "1/2"), ("D5", "1/2")]);
    doc.edit(|t| {
        t.set_dynamic(loc(0, 0, Frac::ZERO), Some(Dynamic::Pp));
        t.set_dynamic(loc(0, 0, f(1, 2)), Some(Dynamic::Ff));
    });
    graces(&mut doc, loc(0, 0, f(1, 2)), false, true, "1/8", &["C5"]);
    let p = Performance::new(doc.score());
    let loud = |n: &Note| p.tracks[n.track].level.at(n.start) + n.accent;
    assert!((loud(&p.notes[1]) - loud(&p.notes[2])).abs() < 0.01);
    assert!(loud(&p.notes[1]) > loud(&p.notes[0]) + 40.0);
}

#[test]
fn percussion_is_struck_by_name_not_pitch() {
    let mut doc = blank(&["percussion"], 1);
    write(&mut doc, 0, &[("F4 F5", "1/4"), ("C#5", "1/4"), ("C5", "1/2")]);
    doc.edit(|t| t.set_tremolo(loc(0, 0, f(1, 2)), 3));
    doc.edit(|t| t.set_graces(loc(0, 0, f(1, 4)), false, |g| g.notes = vec![Grace::new(Dur::new(Base::Eighth), ["C5".parse().unwrap()])]));
    let p = Performance::new(doc.score());
    assert!(p.tracks[0].kit && p.tracks[0].sound(Manner::Solo, Colour::Plain) == ORCHESTRAL);
    let keys: Vec<u8> = p.notes.iter().map(|n| n.key).collect();
    // Bass drum and cymbals, a flam on the rim, then a roll on the snare.
    assert_eq!(keys[..4], [36, 57, 38, 37]);
    assert!(p.notes[2].accent < p.notes[3].accent - 10.0);
    let roll = &p.notes[4..];
    assert!(roll.len() > 15 && roll.iter().all(|n| n.key == 38), "{}", roll.len());
}

fn ornament(doc: &mut Document, l: Loc, o: Ornament) {
    assert!(doc.edit(|t| t.set_ornament(l, Some(o))));
}
fn keys(p: &Performance) -> Vec<u8> {
    p.notes.iter().map(|n| n.key).collect()
}

#[test]
fn a_trill_alternates_with_the_note_above_through_ties() {
    let mut doc = blank(&["flute"], 2);
    doc.edit(|t| t.set_key(0, Key::new(1)));
    write(&mut doc, 0, &[("C5", "1/2"), ("E5", "1/1"), ("G5", "1/4")]);
    let l = loc(0, 0, f(1, 2));
    ornament(&mut doc, l, Ornament::new(OrnamentKind::Trill));
    let p = Performance::new(doc.score());
    let trill: Vec<&Note> = p.notes.iter().filter(|n| (2.0..6.0 - 1e-6).contains(&n.start)).collect();
    // F sharp is in the key. It begins and ends on the note itself, with no gap at the barline.
    assert!((50..58).contains(&trill.len()) && trill.len() % 2 == 1, "{}", trill.len());
    assert!(trill.iter().enumerate().all(|(i, n)| n.key == if i % 2 == 0 { 76 } else { 78 }));
    assert!(trill.windows(2).all(|w| close(w[0].end, w[1].start)));
    assert!(close(trill[trill.len() - 1].end, 6.0));
    // A sign for the note above, and notes after to close with.
    ornament(&mut doc, l, Ornament { above: Some(0), ..Ornament::new(OrnamentKind::Trill) });
    graces(&mut doc, loc(0, 1, f(0, 1)), true, false, "1/16", &["D5", "E5"]);
    let p = Performance::new(doc.score());
    let k = keys(&p);
    assert_eq!(k[1..3], [76, 77]);
    assert_eq!(k[k.len() - 4..], [76, 74, 76, 79]);
}

#[test]
fn a_trill_on_a_drum_is_a_roll() {
    let mut doc = blank(&["timpani", "snare-drum"], 1);
    write(&mut doc, 0, &[("D3", "1/2")]);
    write(&mut doc, 1, &[("B4", "1/2")]);
    for part in 0..2 {
        ornament(&mut doc, loc(part, 0, f(0, 1)), Ornament::new(OrnamentKind::Trill));
    }
    let p = Performance::new(doc.score());
    for (track, key) in [(0, 50), (1, 38)] {
        let roll: Vec<&Note> = p.notes.iter().filter(|n| n.track == track).collect();
        assert!(roll.len() > 30 && roll.iter().all(|n| n.key == key));
    }
}

#[test]
fn turns_and_mordents_begin_the_note_and_then_let_it_be() {
    for (kind, expected) in [
        (OrnamentKind::ShortTrill, vec![72, 74, 72]),
        (OrnamentKind::Mordent, vec![72, 71, 72]),
        (OrnamentKind::Turn, vec![74, 72, 71, 72]),
        (OrnamentKind::InvertedTurn, vec![71, 72, 74, 72]),
    ] {
        let mut doc = blank(&["oboe"], 1);
        write(&mut doc, 0, &[("A4 C5", "1/4"), ("D5", "1/16"), ("E5", "1/64")]);
        ornament(&mut doc, loc(0, 0, f(0, 1)), Ornament::new(kind));
        ornament(&mut doc, loc(0, 0, f(5, 16)), Ornament::new(kind));
        let p = Performance::new(doc.score());
        // The other note of the chord is held under it.
        assert_eq!(p.notes.iter().filter(|n| n.key == 69).count(), 1);
        let mut first: Vec<&Note> = p.notes.iter().filter(|n| n.start < 1.0 - 1e-6 && n.key != 69).collect();
        first.sort_by(|a, b| a.start.total_cmp(&b.start));
        assert_eq!(first.iter().map(|n| n.key).collect::<Vec<_>>(), expected);
        assert!(first[first.len() - 1].start < 0.3 && first[first.len() - 1].end > 0.9);
        // Even the shortest note has room for one.
        assert!(p.notes.iter().all(|n| n.end > n.start && n.end <= 1.25 + 1.0 / 16.0 + 1e-6));
    }
}

#[test]
fn a_glissando_runs_through_the_notes_between() {
    let mut doc = blank(&["harp", "trombone"], 1);
    doc.edit(|t| t.set_key(0, Key::new(1)));
    for part in 0..2 {
        write(&mut doc, part, &[("C4", "1/2"), ("G4", "1/4")]);
        doc.edit(|t| t.set_gliss(loc(part, 0, f(0, 1)), true));
    }
    let p = Performance::new(doc.score());
    let of = |track| -> Vec<(u8, f64)> { p.notes.iter().filter(|n| n.track == track).map(|n| (n.key, n.start)).collect() };
    assert_eq!(of(0), [(60, 0.0), (62, 0.5), (64, 1.0), (66, 1.5), (67, 2.0)]);
    // A trombone passes them all, once it has been heard on the first.
    let slide = of(2);
    assert_eq!(slide.iter().map(|n| n.0).collect::<Vec<_>>(), (60..68).collect::<Vec<u8>>());
    assert!(slide[1].1 > 1.0);
}

#[test]
fn a_spread_chord_is_heard_from_one_end_and_a_breath_makes_room() {
    let mut doc = blank(&["harp"], 1);
    write(&mut doc, 0, &[("C4 E4 G4", "1/4"), ("C4 E4 G4", "1/4"), ("C5", "1/4"), ("D5", "1/4")]);
    doc.edit(|t| {
        t.set_arpeggio(loc(0, 0, f(0, 1)), Some(Arpeggio::Up));
        t.set_arpeggio(loc(0, 0, f(1, 4)), Some(Arpeggio::Down));
        t.toggle_articulation(loc(0, 0, f(1, 2)), Articulation::Breath);
    });
    let p = Performance::new(doc.score());
    assert_eq!(keys(&p), [60, 64, 67, 67, 64, 60, 72, 74]);
    assert!(p.notes.windows(2).all(|w| w[0].start < w[1].start));
    // They are let go together.
    assert!(close(p.notes[0].end, p.notes[2].end));
    assert!(p.notes[6].end < 2.8);
}

#[test]
fn the_speed_changes_bit_by_bit_and_comes_back() {
    let mut doc = blank(&["violin"], 6);
    let gradual = |faster, len, to| Pace::Gradual(Gradual { text: "rit.".into(), faster, len, to });
    doc.edit(|t| {
        t.set_info(1, |i| i.set_pace(f(1, 2), gradual(false, f(1, 1), Some(0.5))));
        t.set_info(3, |i| i.set_pace(f(1, 4), Pace::Back("a tempo".into())));
    });
    let clock = Performance::new(doc.score()).clock;
    // Until then a quarter note lasts a second.
    assert!(close(clock.seconds_at(1, f(1, 2)), 6.0));
    let speeds: Vec<(f64, f64)> = clock.speeds().map(|(at, s)| (at, 240.0 / s)).collect();
    let at = |place: f64| speeds.iter().rfind(|s| s.0 <= place).unwrap().1;
    assert!(speeds.iter().filter(|s| (1.5..2.5).contains(&s.0)).is_sorted_by(|a, b| a.1 > b.1));
    assert!((at(2.0) - 45.0).abs() < 1.0, "halfway there");
    assert!(close(at(2.5), 30.0) && close(at(3.2), 30.0), "it stays slow");
    assert!(close(at(3.25), 60.0));
    // Into a new tempo there is no jump, unless that is the other way.
    let into = |quarters| {
        let mut doc = blank(&["violin"], 3);
        doc.edit(|t| {
            t.set_info(1, |i| i.set_pace(Frac::ZERO, gradual(true, f(1, 1), None)));
            t.set_info(2, |i| i.tempo = Some(Tempo { text: "Presto".into(), quarters }));
        });
        let clock = Performance::new(doc.score()).clock;
        clock.speeds().filter(|s| s.0 < 2.0).last().map(|s| 240.0 / s.1).unwrap()
    };
    assert!((into(160.0) - 160.0).abs() < 4.0);
    assert!((into(40.0) - 60.0 * f64::from(perform::FASTER)).abs() < 1.0);
}

#[test]
fn a_repeat_starts_again_at_its_own_speed_after_slowing_down() {
    let mut doc = blank(&["violin"], 3);
    doc.edit(|t| {
        t.set_info(1, |i| i.set_pace(f(1, 2), Pace::Gradual(Gradual { text: "rit.".into(), faster: false, len: f(1, 2), to: Some(0.5) })));
        t.set_info(1, |i| i.repeat_end = Some(2));
        t.set_info(2, |i| i.set_pace(Frac::ZERO, Pace::Back("a tempo".into())));
    });
    let c = Performance::new(doc.score()).clock;
    let lasts = |m| c.seconds_at(m + 1, Frac::ZERO) - c.seconds_at(m, Frac::ZERO);
    assert!(close(lasts(0), 4.0) && lasts(1) > 4.5);
    assert!(close(lasts(2), 4.0) && close(lasts(3), lasts(1)) && close(lasts(4), 4.0));
}

#[test]
fn a_note_by_itself_is_played_as_it_would_be_there() {
    let mut doc = blank(&["violin", "violin", "double-bass", "percussion"], 2);
    mark(&mut doc, 1, 1, f(1, 4), words("pizz."));
    write(&mut doc, 1, &[("A4", "1/4")]);
    assert!(doc.edit(|t| t.set_dynamic(loc(1, 0, Frac::ZERO), Some(Dynamic::Ppp))));
    let a = "A4".parse().unwrap();
    let hear = |l: Loc| Performance::glimpse(doc.score(), l, &[a]);
    let (before, after) = (hear(loc(1, 1, f(0, 1))), hear(loc(1, 1, f(1, 4))));
    assert_eq!((before.notes[0].manner, after.notes[0].manner), (Manner::Section, Manner::Pizzicato));
    assert_eq!((before.tracks[0].desk, before.notes[0].key, before.notes[0].start), (1, 69, 0.0));
    assert!(before.tracks[0].level.at(0.0) > 60.0, "a soft passage can still be heard");
    let drum = doc.score().parts[3].instrument.kit[0].clone();
    let struck = Performance::glimpse(doc.score(), loc(3, 0, f(0, 1)), &[drum.at]);
    assert_eq!(struck.notes[0].key, drum.key);
}

#[test]
fn a_change_of_instrument_changes_the_sound() {
    let mut doc = blank(&["flute", "timpani"], 4);
    write(&mut doc, 0, &[("C5", "1/1"), ("C5", "1/1"), ("C5", "1/1"), ("C5", "1/1")]);
    doc.edit(|t| {
        t.set_instrument(0, 1, instrument("piccolo").unwrap());
        t.set_instrument(0, 2, instrument("snare-drum").unwrap());
        let own = t.score().parts[0].instrument.clone();
        t.set_instrument(0, 3, own);
        t.set_info(2, |i| i.repeat_end = Some(2));
    });
    let p = Performance::new(doc.score());
    let heard: Vec<(&str, bool)> = p.notes.iter().map(|n| (&p.tracks[n.track].instrument[..], p.tracks[n.track].kit)).collect();
    let once = [("flute", false), ("piccolo", false), ("snare-drum", true)];
    assert_eq!(heard, [&once[..], &once[..], &[("flute", false)]].concat());
    assert_eq!(keys(&p)[..3], [72, 72, 38]);
    assert!(p.tracks.iter().all(|t| t.staff == staff(0) || t.instrument == "timpani"));
    let one = Performance::glimpse(doc.score(), loc(0, 1, f(0, 1)), &["C5".parse().unwrap()]);
    assert_eq!(one.tracks[0].instrument, "piccolo");
}

#[test]
fn a_pedal_lets_notes_ring_until_it_is_let_go() {
    let ends = |id: &str| {
        let mut doc = blank(&[id], 2);
        write(&mut doc, 0, &[("C5", "1/4"), ("D5", "1/4"), ("E5", "1/4"), ("F5", "1/4")]);
        // Down from the second note to the end of the third, on whichever staff is last.
        let last = StaffId { part: 0, staff: doc.score().parts[0].staves.len() - 1 };
        let kind = DirectionKind::Pedal { len: f(1, 2) };
        doc.edit(|t| t.add_direction(last, 0, Direction::new(f(1, 4), kind)));
        let p = Performance::new(doc.score());
        let beat = p.notes[1].start;
        p.notes.iter().map(|n| (n.end / beat * 10.0).round() / 10.0).collect::<Vec<_>>()
    };
    let (piano, flute) = (ends("piano"), ends("flute"));
    assert_eq!(piano[1..3], [3.0, 3.0]);
    assert_eq!((piano[0], piano[3]), (flute[0], flute[3]));
    assert!(flute[1] <= 2.0);
}

#[test]
fn upper_voices_follow_the_marks_over_the_staff() {
    let id = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("", vec![instrument("horn-f").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let at = |measure, voice, n| Loc { staff: id, measure, voice, at: Frac::new(n, 4) };
    doc.edit(|t| {
        for m in 0..2 {
            for n in 0..4 {
                t.enter(at(m, 0, n), Dur::new(Base::Quarter), &["C5".parse().unwrap()]);
                t.enter(at(m, 1, n), Dur::new(Base::Quarter), &["C4".parse().unwrap()]);
            }
        }
        t.set_dynamic(at(0, 0, 0), Some(Dynamic::P));
    });
    let loudness = |doc: &Document| {
        let what = Performance::new(doc.score());
        let of = |key| what.notes.iter().filter(|n| n.key == key).map(|n| what.tracks[n.track].level.at(n.start + 0.001)).collect::<Vec<f32>>();
        (what.tracks.len(), of(72), of(60))
    };
    // What only one has is for both.
    let (tracks, upper, lower) = loudness(&doc);
    assert_eq!((tracks, upper), (1, lower));
    let hair = |shape, above| Direction { above, ..Direction::new(Frac::ZERO, DirectionKind::Hairpin { words: None, shape, len: Frac::ONE }) };
    doc.edit(|t| {
        t.add_direction(id, 0, hair(Hairpin::Crescendo, true));
        t.set_dynamic(at(1, 0, 0), Some(Dynamic::F));
        t.set_dynamic(at(1, 1, 0), Some(Dynamic::Pp));
    });
    let (tracks, upper, lower) = loudness(&doc);
    assert_eq!(tracks, 2);
    assert!(upper[..5].is_sorted() && upper[4] > upper[0] + 40.0, "{upper:?}");
    assert!(lower[..4].iter().all(|l| *l == lower[0]) && lower[4] < lower[0], "{lower:?}");
}

#[test]
fn everybody_stops_at_a_caesura() {
    let mut doc = blank(&["flute", "oboe"], 2);
    for part in 0..2 {
        write(&mut doc, part, &[("C5", "1/1"), ("C5", "1/1")]);
    }
    doc.edit(|t| t.toggle_articulation(loc(0, 0, f(0, 1)), Articulation::Caesura));
    let p = Performance::new(doc.score());
    assert!(starts(&p).iter().zip([0.0, 0.0, 4.7, 4.7]).all(|(a, b)| close(*a, b)), "{:?}", starts(&p));
    let first: Vec<f64> = p.notes.iter().filter(|n| n.start < 1.0).map(|n| n.end).collect();
    assert!(first.iter().all(|e| (3.7..4.0).contains(e)), "{first:?}");
}

#[test]
fn a_fermata_over_a_barline_is_a_silence() {
    let mut doc = blank(&["flute", "oboe"], 3);
    write(&mut doc, 0, &[("C5", "1/1"), ("D5", "1/1"), ("E5", "1/1")]);
    doc.edit(|t| {
        t.set_info(0, |i| i.fermata = Some(Articulation::Fermata));
        t.set_info(1, |i| i.fermata = Some(Articulation::ShortFermata));
    });
    let p = Performance::new(doc.score());
    assert!(starts(&p).iter().zip([0.0, 6.0, 11.2]).all(|(a, b)| close(*a, b)), "{:?}", starts(&p));
    assert!(p.notes[0].end < 4.0);
}

#[test]
fn a_short_fermata_is_held_for_less_and_a_long_one_for_more() {
    let second = |a: Articulation| {
        let mut doc = blank(&["flute"], 1);
        write(&mut doc, 0, &[("C5", "1/2"), ("C5", "1/2")]);
        doc.edit(|t| t.toggle_articulation(loc(0, 0, f(0, 1)), a));
        starts(&Performance::new(doc.score()))[1]
    };
    assert_eq!([Articulation::ShortFermata, Articulation::Fermata, Articulation::LongFermata].map(second), [3.0, 4.0, 6.0]);
}

#[test]
fn a_plus_mutes_a_horn_and_plucks_a_violin() {
    let mut doc = blank(&["horn-f", "violin"], 1);
    for part in 0..2 {
        write(&mut doc, part, &[("C5", "1/2"), ("C5", "1/2")]);
        doc.edit(|t| t.toggle_articulation(loc(part, 0, f(0, 1)), Articulation::Stopped));
    }
    let p = Performance::new(doc.score());
    let how = |track: usize| p.notes.iter().filter(|n| n.track == track).map(|n| (n.manner, n.colour)).collect::<Vec<_>>();
    assert_eq!(how(0), [(Manner::Solo, Colour::Muted), (Manner::Solo, Colour::Plain)]);
    assert_eq!(how(1), [(Manner::Pizzicato, Colour::Plain), (Manner::Solo, Colour::Plain)]);
}

#[test]
fn a_metronome_follows_the_groups_of_each_measure() {
    let mut doc = blank(&["flute"], 3);
    doc.edit(|t| {
        t.set_length(0, f(1, 4));
        t.set_time(2, TimeSig::new(7, 8));
    });
    let p = Performance::new(doc.score());
    let all: Vec<(f64, char)> = p.beats.iter().map(|b| (b.at, match b.weight { Weight::Measure => 'M', Weight::Group => 'G', Weight::Beat => 'b' })).collect();
    let said: String = all.iter().map(|b| b.1).collect();
    assert_eq!(&said[..12], "bMbbbMbGbGbb");
    assert!(close(all[1].0, 1.0) && close(all[5].0, 5.0) && close(all[6].0, 5.5));
}

#[test]
fn a_whole_measure_is_counted_and_what_comes_before_the_start() {
    let mut doc = blank(&["flute"], 3);
    let count = |doc: &Document, seconds: f64| {
        let (beats, length) = Performance::new(doc.score()).count_in(seconds);
        (beats.len(), beats.iter().filter(|b| b.weight == Weight::Measure).count(), length)
    };
    assert_eq!(count(&doc, 4.0), (4, 1, 4.0));
    assert_eq!(count(&doc, 6.0), (6, 2, 6.0));
    doc.edit(|t| t.set_length(0, f(1, 4)));
    assert_eq!(count(&doc, 0.0), (7, 2, 7.0), "one two three four, one two three");
}

#[test]
fn a_passage_takes_in_the_repeats_within_it() {
    let mut doc = blank(&["flute"], 4);
    doc.edit(|t| t.set_info(1, |i| i.repeat_end = Some(2)));
    let p = Performance::new(doc.score());
    let measures = |from, to| p.passage((from, Frac::ZERO), (to, f(1, 1)));
    assert_eq!(measures(1, 1), Some((4.0, 8.0)));
    // Played as 1 2 1 2 3 4.
    assert_eq!(measures(0, 2), Some((0.0, 20.0)));
    assert_eq!(measures(3, 3), Some((20.0, 24.0)));
    assert_eq!(p.passage((1, f(1, 2)), (1, f(1, 2))), None);
}

#[test]
fn a_silent_measure_is_held_as_a_whole() {
    let mut doc = blank(&["flute", "oboe"], 3);
    write(&mut doc, 0, &[("C5", "1/1"), ("D5", "1/1"), ("E5", "1/1")]);
    doc.edit(|t| { t.set_fermata(staff(1), 1, Some(Articulation::Fermata)); });
    let p = Performance::new(doc.score());
    assert!(starts(&p).iter().zip([0.0, 4.0, 12.0]).all(|(a, b)| close(*a, b)), "{:?}", starts(&p));
}

#[test]
fn an_artificial_harmonic_sounds_two_octaves_up() {
    let mut doc = blank(&["violin", "flute"], 2);
    write(&mut doc, 0, &[("C4", "1/4"), ("D4", "1/2"), ("G4", "1/4")]);
    write(&mut doc, 1, &[("C5", "1/4")]);
    let at = |n: i64| loc(0, 0, f(n, 4));
    assert!(doc.edit(|t| t.set_harmonic(at(0), true) && t.set_harmonic(at(1), true) && !t.set_harmonic(at(0), true)));
    let notes = |doc: &Document, at: Loc| doc.score().event(at).unwrap().notes.iter().map(|n| (n.pitch.to_string(), n.head)).collect::<Vec<_>>();
    assert_eq!(notes(&doc, at(0)), [("C4".to_string(), Head::Normal), ("F4".to_string(), Head::Diamond)]);
    let keys = |doc: &Document| Performance::new(doc.score()).notes.iter().filter(|n| n.track == 0).map(|n| n.key).collect::<Vec<_>>();
    assert_eq!(keys(&doc), [84, 86, 67]);
    // Touched a fifth above, it is an octave and a fifth; at no node, both are heard.
    doc.edit(|t| t.repitch(at(0), "F4".parse().unwrap(), "G4".parse().unwrap()));
    doc.edit(|t| t.repitch(at(1), "G4".parse().unwrap(), "Ab4".parse().unwrap()));
    assert_eq!(keys(&doc), [79, 62, 68, 67]);
    // Heard by itself, whichever note is meant.
    let one = |p: &str| Performance::glimpse(doc.score(), at(0), &[p.parse().unwrap()]).notes.iter().map(|n| n.key).collect::<Vec<_>>();
    assert_eq!((one("C4"), one("G4")), (vec![79], vec![79]));
    // A wind player has no string to touch.
    doc.edit(|t| t.set_harmonic(loc(1, 0, Frac::ZERO), true));
    assert_eq!(Performance::new(doc.score()).notes.iter().filter(|n| n.track == 1).count(), 2);
    assert!(doc.edit(|t| t.set_harmonic(at(0), false)));
    assert_eq!(notes(&doc, at(0)), [("C4".to_string(), Head::Normal)]);
}

#[test]
fn a_harmonic_is_held_through_its_ties() {
    let mut doc = blank(&["cello"], 2);
    write(&mut doc, 0, &[("C3", "1/1"), ("C3", "1/2")]);
    doc.edit(|t| t.toggle_tie(loc(0, 0, Frac::ZERO), "C3".parse().unwrap()));
    doc.edit(|t| t.set_harmonic(loc(0, 0, Frac::ZERO), true));
    let next = doc.score().event(loc(0, 1, Frac::ZERO)).unwrap();
    assert_eq!(next.notes.len(), 2);
    let p = Performance::new(doc.score());
    assert_eq!(p.notes.iter().map(|n| n.key).collect::<Vec<_>>(), [72]);
    assert!(p.notes[0].end > 5.0);
}

#[test]
fn a_cresc_with_dashes_lasts_as_long_as_they_do() {
    let level = |kind: DirectionKind| {
        let mut doc = blank(&["violin"], 8);
        write(&mut doc, 0, &[("C5", "1/1"); 8]);
        mark(&mut doc, 0, 0, Frac::ZERO, kind);
        let p = Performance::new(doc.score());
        [2.0, 6.0, 12.0].map(|m| p.tracks[0].level.at(m * 2.0 * 0.999))
    };
    let line = level(DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: f(6, 1), words: Some("cresc.".into()) });
    let pin = level(DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: f(6, 1), words: None });
    assert_eq!(line, pin);
    assert!(line[0] < line[1]);
}

#[test]
fn both_halves_of_a_divided_section_play_as_they_were_told_before() {
    let mut doc = blank(&["violin"], 4);
    write(&mut doc, 0, &[("C5 E5", "1/1"), ("C5 E5", "1/1"), ("C5 E5", "1/1"), ("C5 E5", "1/1")]);
    mark(&mut doc, 0, 0, Frac::ZERO, words("pizz."));
    mark(&mut doc, 0, 0, Frac::ZERO, DirectionKind::Dynamic(Dynamic::Pp));
    let keys = |p: &Performance| { let mut k: Vec<(i64, u8)> = p.notes.iter().map(|n| (n.start.round() as i64, n.key)).collect(); k.sort(); k };
    let before = keys(&Performance::new(doc.score()));
    doc.edit(|t| t.divide(staff(0), 1..3));
    let p = Performance::new(doc.score());
    assert_eq!(keys(&p), before);
    assert!(p.notes.iter().all(|n| n.manner == Manner::Pizzicato));
    let soft = p.tracks[p.notes[0].track].level.at(0.0);
    assert!(p.notes.iter().all(|n| p.tracks[n.track].level.at(n.start) == soft));
}

#[test]
fn a_grace_note_tied_to_its_note_is_heard_once_and_one_with_a_trill_shakes() {
    let mut doc = blank(&["flute"], 2);
    write(&mut doc, 0, &[("C5", "1/2"), ("E5", "1/2")]);
    let at = loc(0, 0, f(1, 2));
    let small = |s: &str| Grace::new(Dur::new(Base::N16), [s.parse().unwrap()]);
    doc.edit(|t| t.set_graces(at, false, |g| g.notes = vec![small("D5"), small("E5")]));
    let apart = Performance::new(doc.score());
    assert_eq!(apart.notes.iter().map(|n| n.key).collect::<Vec<_>>(), [72, 74, 76, 76]);
    doc.edit(|t| t.toggle_grace_tie(at, GraceId { after: false, index: 1 }, "E5".parse().unwrap()));
    let tied = Performance::new(doc.score());
    assert_eq!(tied.notes.iter().map(|n| n.key).collect::<Vec<_>>(), [72, 74, 76]);
    assert!(close(tied.notes[2].start, apart.notes[2].start) && close(tied.notes[2].end, apart.notes[3].end));

    doc.edit(|t| t.set_grace_ornament(at, GraceId { after: false, index: 0 }, Some(OrnamentKind::ShortTrill)));
    let shaken = Performance::new(doc.score());
    assert_eq!(shaken.notes.iter().map(|n| n.key).collect::<Vec<_>>(), [72, 74, 76, 74, 76]);
    assert!(shaken.notes[1..4].iter().all(|n| n.start < 2.0));
}

#[test]
fn a_note_that_both_halves_of_a_section_play_is_no_louder() {
    let mut doc = blank(&["violin"], 2);
    write(&mut doc, 0, &[("C5", "1/1"), ("D5", "1/1")]);
    let before = Performance::new(doc.score());
    let second = doc.edit(|t| t.divide(staff(0), 0..2)).unwrap();
    let sounds = |p: &Performance| p.notes.iter().map(|n| (n.key, n.start, n.end)).collect::<Vec<_>>();
    assert_eq!(sounds(&Performance::new(doc.score())), sounds(&before));
    // Two notes, once they differ.
    doc.edit(|t| t.enter(Loc { staff: second, ..loc(0, 1, Frac::ZERO) }, Dur::new(Base::Half), &["B4".parse().unwrap()]));
    assert_eq!(Performance::new(doc.score()).notes.iter().map(|n| n.key).collect::<Vec<_>>(), [72, 74, 71]);
}

#[test]
fn measures_with_signs_play_what_was_before() {
    let mut doc = blank(&["flute"], 4);
    write(&mut doc, 0, &[("C5", "1/2"), ("E5", "1/2"), ("G5", "1/1")]);
    doc.edit(|t| assert!(t.repeat_before(&[staff(0)], 2..4, 2)));
    let p = Performance::new(doc.score());
    assert_eq!(p.notes.iter().map(|n| n.key).collect::<Vec<_>>(), [72, 76, 79, 72, 76, 79]);
    assert!(close(p.notes[3].start, 8.0));
}
