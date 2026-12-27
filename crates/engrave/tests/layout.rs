//! Exercises layout through the same calls the app makes.

use engrave::*;
use score::*;
use std::collections::BTreeMap;

fn full(doc: &Document) -> View {
    View::full(doc.score(), false)
}

fn sounding_events(s: &Score, staves: &[StaffId]) -> Vec<Elem> {
    let mut out = Vec::new();
    for &staff in staves {
        for measure in 0..s.measures.len() {
            for voice in 0..VOICES {
                for (at, e) in with_onsets(s.voice(staff, measure, voice)) {
                    let loc = Loc { staff, measure, voice, at };
                    out.extend(e.all_notes().map(|n| Elem::new(loc, Some(n.pitch))));
                    let small = |(id, g): (GraceId, &Grace)| {
                        g.pitches().map(|p| Elem { loc, grace: Some(id), pitch: Some(p) }).collect::<Vec<_>>()
                    };
                    out.extend(e.all_graces().flat_map(small));
                }
            }
        }
    }
    out
}

#[test]
fn an_edit_re_engraves_only_its_neighbourhood() {
    let mut doc = Document::new(demo());
    let mut e = Engraver::default();
    let view = full(&doc);
    e.layout(&doc, &view, Flow::Continuous);
    let first = e.engraved();
    let loc = Loc { staff: StaffId { part: 1, staff: 0 }, measure: 5, voice: 0, at: Frac::ZERO };
    doc.edit(|t| t.enter(loc, Dur::new(Base::Quarter), &["A5".parse().unwrap()]));
    e.layout(&doc, &view, Flow::Continuous);
    assert!(e.engraved() - first <= 3, "{} measures", e.engraved() - first);
}

#[test]
fn incremental_layout_matches_layout_from_scratch() {
    let mut doc = Document::new(demo());
    let mut e = Engraver::default();
    let view = full(&doc);
    e.layout(&doc, &view, Flow::Continuous);
    const VIOLIN: StaffId = StaffId { part: 19, staff: 0 };
    fn at(measure: usize) -> Loc {
        Loc { staff: VIOLIN, measure, voice: 0, at: Frac::new(1, 2) }
    }
    type Edit = Box<dyn Fn(&mut Tx)>;
    let edits: Vec<Edit> = vec![
        Box::new(|t| { t.enter(at(1), Dur::new(Base::Whole), &["C5".parse().unwrap()]); }),
        Box::new(|t| t.set_clef(VIOLIN, 3, Some(Clef::Bass))),
        Box::new(|t| t.set_key(2, Key::new(-5))),
        Box::new(|t| t.add_direction(VIOLIN, 1, Direction::new(Frac::new(1, 4), DirectionKind::Hairpin { words: None, shape: Hairpin::Diminuendo, len: Frac::new(9, 4) }))),
        Box::new(|t| t.insert_measures(4, 2)),
        Box::new(|t| t.remove_measures(2..5)),
        Box::new(|t| { t.set_time(0, TimeSig::new(3, 4)); }),
    ];
    let check = |doc: &Document, e: &mut Engraver| {
        let a = e.layout(doc, &view, Flow::Continuous).draw(doc.score(), Rect::EVERYTHING);
        let b = Engraver::default().layout(doc, &view, Flow::Continuous).draw(doc.score(), Rect::EVERYTHING);
        assert_eq!(a.items.len(), b.items.len());
        for (a, b) in a.items.iter().zip(&b.items) {
            assert_eq!(a, b);
        }
    };
    let n = edits.len();
    for f in edits {
        doc.edit(|t| f(t));
        check(&doc, &mut e);
    }
    for _ in 0..n {
        doc.undo();
        check(&doc, &mut e);
    }
}

#[test]
fn every_note_can_be_touched_where_it_is_drawn() {
    let doc = Document::new(demo());
    for flow in [Flow::Continuous, Flow::Wrapped { width: 60.0 }, Flow::Pages { width: 270.0, height: 380.0, margin: 12.0 }] {
        let layout = Engraver::default().layout(&doc, &full(&doc), flow);
        for e in sounding_events(doc.score(), layout.staves()) {
            let p = layout.position(e).unwrap();
            let hit = layout.pick(p, 1.0).unwrap();
            // Voices in unison share a head.
            assert_eq!((hit.loc.staff, hit.loc.measure, hit.loc.at, hit.pitch), (e.loc.staff, e.loc.measure, e.loc.at, e.pitch));
        }
    }
}

#[test]
fn touching_a_drawn_note_locates_its_time_and_pitch() {
    let doc = Document::new(demo());
    let s = doc.score();
    for concert in [false, true] {
        let layout = Engraver::default().layout(&doc, &View::full(s, concert), Flow::Continuous);
        for e in sounding_events(s, layout.staves()) {
            let place = layout.locate(layout.position(e).unwrap()).unwrap();
            // Far ledger lines may be nearer to the next staff.
            if place.staff != e.loc.staff {
                continue;
            }
            let (_, to_written) = s.written_key(e.loc.staff.part, e.loc.measure, concert);
            assert_eq!(place.written_diatonic(s, e.loc.at), e.pitch.unwrap().transpose(to_written).diatonic());
            if e.pitch.is_some() && place.x == layout.x_of(e.loc.measure, e.loc.at).unwrap() + 0.59 {
                let loc = place.snap(&layout, s, e.loc.voice, Dur::new(Base::N64)).unwrap();
                assert_eq!(loc.at, e.loc.at);
            }
        }
    }
}

#[test]
fn systems_fill_the_page_width_and_stay_on_the_paper() {
    let mut doc = Document::new(demo());
    doc.edit(|t| t.append_measures(60));
    let flow = Flow::Pages { width: 120.0, height: 170.0, margin: 8.0 };
    for part in 0..doc.score().parts.len() {
        let layout = Engraver::default().layout(&doc, &View { parts: vec![part], concert: false }, flow);
        let pages = layout.pages();
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        for i in scene.items {
            if let Shape::Quad(p) = i.shape {
                assert!(p.iter().all(|p| p.x > 5.0 && p.x < 112.2), "{p:?}");
                assert!(pages.iter().any(|r| p.iter().all(|p| p.y > r.min.y && p.y < r.max.y)), "{p:?}");
            }
        }
    }
}

#[test]
fn a_part_condenses_silence_but_a_score_does_not() {
    let mut doc = Document::new(demo());
    doc.edit(|t| t.append_measures(200));
    let flow = Flow::Pages { width: 270.0, height: 380.0, margin: 12.0 };
    let part = Engraver::default().layout(&doc, &View { parts: vec![0], concert: false }, flow);
    let score = Engraver::default().layout(&doc, &full(&doc), flow);
    assert_eq!(part.systems(), 1);
    assert!(score.systems() > 5);
}

#[test]
fn slots_offer_only_places_a_note_can_go() {
    let mut s = Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(3, 4), Key::new(0));
    let v = StaffId { part: 0, staff: 0 };
    let f = |v: &[(i64, i64)]| v.iter().map(|(a, b)| Frac::new(*a, *b)).collect::<Vec<_>>();
    assert_eq!(slots(&s, v, 0, 0, Dur::new(Base::Quarter)), f(&[(0, 1), (1, 4), (1, 2)]));
    assert_eq!(slots(&s, v, 0, 0, "1/4:3/2".parse().unwrap()), f(&[(0, 1)]));
    s.parts[0].staves[0].measures[0].voices[0] = vec![
        Event::chord(Dur::dotted(Base::Quarter), vec![Note::new("C5".parse().unwrap())]),
        Event::rest(Dur::new(Base::Eighth)),
        Event::rest(Dur::new(Base::Quarter)),
    ];
    assert_eq!(slots(&s, v, 0, 0, Dur::new(Base::Eighth)), f(&[(0, 1), (3, 8), (1, 2), (5, 8)]));
}

#[test]
fn a_large_score_lays_out_quickly() {
    let mut doc = Document::new(demo());
    let clip = doc.score().copy(&doc.score().staff_ids().collect::<Vec<_>>(), 0..8);
    doc.edit(|t| {
        t.set_time(8, TimeSig::new(4, 4));
        t.append_measures(400);
        for i in 0..50 {
            t.paste(&clip, StaffId { part: 0, staff: 0 }, 12 + i * 8);
        }
    });
    let mut e = Engraver::default();
    let view = full(&doc);
    e.layout(&doc, &view, Flow::Continuous);
    let loc = Loc { staff: StaffId { part: 1, staff: 0 }, measure: 200, voice: 0, at: Frac::ZERO };
    let start = std::time::Instant::now();
    doc.edit(|t| t.enter(loc, Dur::new(Base::Quarter), &["A5".parse().unwrap()]));
    let layout = e.layout(&doc, &view, Flow::Continuous);
    layout.draw(doc.score(), Rect::new(2000.0, 0.0, 2150.0, 260.0));
    // Generous: the point is that it does not grow into something a finger would notice.
    assert!(start.elapsed().as_millis() < 100, "{:?}", start.elapsed());
    println!("edit, layout and draw at 412 measures: {:?}", start.elapsed());
}

const FLOWS: [Flow; 3] =
    [Flow::Continuous, Flow::Wrapped { width: 60.0 }, Flow::Pages { width: 270.0, height: 380.0, margin: 12.0 }];

fn bounds(i: &Item) -> Rect {
    match i.shape {
        Shape::Glyph { face, ch, at, size, .. } => {
            let b = glyph(face, ch).bounds.unwrap_or(Rect::new(0.0, 0.0, 0.0, 0.0));
            Rect::new(at.x + b.min.x * size, at.y + b.min.y * size, at.x + b.max.x * size, at.y + b.max.y * size)
        }
        Shape::Quad(p) | Shape::Curve { p, .. } => {
            let (x, y) = (p.map(|p| p.x), p.map(|p| p.y));
            let (lo, hi) = (|v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min), |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max));
            Rect::new(lo(x), lo(y), hi(x), hi(y))
        }
    }
}

#[test]
fn hairpins_and_words_touch_neither_notes_nor_each_other() {
    let doc = Document::new(demo());
    for flow in FLOWS {
        let scene = Engraver::default().layout(&doc, &full(&doc), flow).draw(doc.score(), Rect::EVERYTHING);
        let (marks, rest): (Vec<&Item>, Vec<&Item>) = scene.items.iter().partition(|i| i.mark.is_some_and(|m| !matches!(m, MarkId::Slur(_))));
        let notes: Vec<_> = rest.into_iter().filter(|i: &&Item| i.elem.is_some()).collect();
        assert!(marks.len() > 40);
        for m in &marks {
            for n in &notes {
                assert!(!bounds(m).intersects(&bounds(n)), "{:?} on {:?} in {flow:?}", m.mark, n.elem);
            }
            for o in marks.iter().filter(|o| o.mark != m.mark) {
                assert!(!bounds(m).intersects(&bounds(o)), "{:?} on {:?} in {flow:?}", m.mark, o.mark);
            }
        }
    }
}

#[test]
fn every_mark_can_be_touched_where_it_is_drawn() {
    let doc = Document::new(demo());
    for flow in FLOWS {
        let layout = Engraver::default().layout(&doc, &full(&doc), flow);
        let mut count = 0;
        for &staff in layout.staves() {
            for measure in 0..doc.score().measures.len() {
                for index in 0..doc.score().staff_measure(staff, measure).directions.len() {
                    let id = DirectionId { staff, measure, index };
                    let r = layout.mark_rect(id).unwrap();
                    let middle = pt((r.min.x + r.max.x) / 2.0, (r.min.y + r.max.y) / 2.0);
                    assert_eq!(layout.pick_mark(middle, 0.5), Some(id.into()));
                    count += 1;
                }
            }
        }
        assert!(count > 20);
    }
}

#[test]
fn a_hairpin_stops_short_of_dynamics_and_goes_on_over_a_system_break() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let v = StaffId { part: 0, staff: 0 };
    let at = |measure, n, d| Loc { staff: v, measure, voice: 0, at: Frac::new(n, d) };
    doc.edit(|t| {
        for (l, d) in [(at(0, 0, 1), Dynamic::P), (at(1, 0, 1), Dynamic::F)] {
            t.enter(l, Dur::new(Base::Whole), &["C5".parse().unwrap()]);
            t.set_dynamic(l, Some(d));
        }
        // Begins on the p and ends at the barline, which is where the f begins.
        t.add_direction(v, 0, Direction::new(Frac::ZERO, DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::ONE }));
    });
    let place = |doc: &Document, flow| {
        let scene = Engraver::default().layout(doc, &full(doc), flow).draw(doc.score(), Rect::EVERYTHING);
        let dynamic = |d| scene.items.iter().find(|i| matches!(i.shape, Shape::Glyph { ch, .. } if ch == dynamic_glyph(d))).map(bounds).unwrap();
        let lines: Vec<Rect> = scene.items.iter().filter(|i| matches!(i.mark, Some(MarkId::Direction(_)))).map(bounds).collect();
        (dynamic(Dynamic::P), lines, dynamic(Dynamic::F))
    };
    let (p, lines, f) = place(&doc, Flow::Continuous);
    assert_eq!(lines.len(), 2);
    assert!(lines.iter().all(|l| l.min.x > p.max.x && l.max.x < f.min.x && l.max.x > f.min.x - 2.0));

    doc.edit(|t| {
        let kind = DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::new(3, 2) };
        t.add_direction(v, 0, Direction::new(Frac::ZERO, kind));
    });
    let (_, lines, _) = place(&doc, Flow::Wrapped { width: 24.0 });
    assert_eq!(lines.len(), 4, "two lines on each system");
}

#[test]
fn slurs_go_on_through_systems_and_phrase_marks_clear_them() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 6, TimeSig::new(4, 4), Key::new(0)));
    let at = |measure, n| Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice: 0, at: Frac::new(n, 4) };
    doc.edit(|t| {
        for measure in 0..6 {
            for n in 0..4 {
                t.enter(at(measure, n), Dur::new(Base::Quarter), &["C6".parse().unwrap()]);
            }
        }
        t.toggle_slur(at(0, 0), at(0, 1));
        t.toggle_slur(at(0, 2), at(0, 3));
        t.toggle_slur(at(0, 0), at(5, 3));
    });
    let curves = |flow| {
        let scene = Engraver::default().layout(&doc, &full(&doc), flow).draw(doc.score(), Rect::EVERYTHING);
        let all = scene.items.iter().filter_map(|i| if let Shape::Curve { p, .. } = i.shape { Some(p) } else { None });
        all.collect::<Vec<_>>()
    };
    let one = curves(Flow::Continuous);
    assert_eq!(one.len(), 3);
    // Up is less. The phrase mark is over both ends of the slurs beneath it.
    let (first, phrase) = (one[0], one[2]);
    assert!(phrase[0].y < first[0].y - 0.5 && phrase[1].y < first[1].y);
    // A part of it on every system, also on those where it neither starts nor ends.
    let systems = Engraver::default().layout(&doc, &full(&doc), Flow::Wrapped { width: 40.0 }).systems();
    assert!(systems > 2);
    assert_eq!(curves(Flow::Wrapped { width: 40.0 }).len(), 2 + systems);
}

#[test]
fn dynamics_during_a_note_or_rest_have_room_and_can_be_touched() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let v = StaffId { part: 0, staff: 0 };
    doc.edit(|t| {
        let l = Loc { staff: v, measure: 0, voice: 0, at: Frac::ZERO };
        t.enter(l, Dur::new(Base::Whole), &["C5".parse().unwrap()]);
        t.set_dynamic(l, Some(Dynamic::Sffz));
        for measure in 0..2 {
            for (beat, d) in [(1, Dynamic::Pppp), (2, Dynamic::Mf), (3, Dynamic::Ffff)] {
                t.add_direction(v, measure, Direction::new(Frac::new(beat, 4), DirectionKind::Dynamic(d)));
            }
        }
    });
    let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous);
    let scene = layout.draw(doc.score(), Rect::EVERYTHING);
    let sffz = scene.items.iter().find(|i| matches!(i.shape, Shape::Glyph { ch, .. } if ch == dynamic_glyph(Dynamic::Sffz))).map(bounds).unwrap();
    let mut end = sffz.max.x;
    for measure in 0..2 {
        for index in 0..3 {
            let r = layout.mark_rect(DirectionId { staff: v, measure, index }).unwrap();
            assert!(r.min.x > end, "{index} of measure {measure} starts at {} before {end}", r.min.x);
            end = r.max.x;
        }
    }
}

#[test]
fn long_words_do_not_squash_a_short_hairpin() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let v = StaffId { part: 0, staff: 0 };
    doc.edit(|t| {
        for n in 0..4 {
            t.enter(Loc { staff: v, measure: 0, voice: 0, at: Frac::new(n, 4) }, Dur::new(Base::Quarter), &["C5".parse().unwrap()]);
        }
        let at = Frac::ZERO;
        t.add_direction(v, 0, Direction::new(at, DirectionKind::Expression("molto cantando".into())));
        t.add_direction(v, 0, Direction::new(at, DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::new(1, 2) }));
    });
    let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous);
    let rect = |index| layout.mark_rect(DirectionId { staff: v, measure: 0, index }).unwrap();
    let (words, pin) = (rect(0), rect(1));
    assert!(pin.max.x - pin.min.x > 3.0 && words.min.y >= pin.max.y, "{pin:?} {words:?}");
}

#[test]
fn tremolo_strokes_leave_room_on_every_stem() {
    let i = vec![instrument("violin").unwrap()];
    for (pitch, dur, strokes) in [("C4", "1/4", 3), ("B6", "1/8", 3), ("G5", "1/2", 5), ("E4", "1/16", 2), ("A4", "1/1", 3)] {
        let mut doc = Document::new(Score::new("", i.clone(), 1, TimeSig::new(4, 4), Key::new(0)));
        let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
        doc.edit(|t| {
            t.enter(loc, dur.parse().unwrap(), &[pitch.parse().unwrap()]);
            t.set_tremolo(loc, strokes);
        });
        let scene = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous).draw(doc.score(), Rect::EVERYTHING);
        let glyphs = |from: u32, to: u32| {
            let pick = move |i: &&Item| matches!(i.shape, Shape::Glyph { ch, .. } if (from..=to).contains(&(ch as u32)));
            scene.items.iter().filter(pick).map(bounds).collect::<Vec<_>>()
        };
        let (strokes, heads) = (glyphs(0xE220, 0xE224), glyphs(0xE0A0, 0xE0A4));
        assert_eq!((strokes.len(), heads.len()), (1, 1));
        assert!(!strokes[0].intersects(&heads[0]), "{pitch} {dur}: {strokes:?} on {heads:?}");
    }
}

/// The demo with a sign of every kind, crowded together at the start.
fn signs() -> Score {
    let mut s = demo();
    let m = &mut s.measures;
    (m[0].segno, m[1].repeat_start) = (true, true);
    (m[2].ending, m[2].repeat_end) = (vec![1], Some(2));
    (m[3].ending, m[3].to_coda) = (vec![2], true);
    (m[4].repeat_start, m[5].repeat_end, m[6].repeat_start, m[6].repeat_end) = (true, Some(2), true, Some(3));
    (m[7].fine, m[8].jump) = (true, Some(Jump { to: Target::Segno, until: Until::Coda }));
    (m[9].coda, m[10].ending, m[10].repeat_end, m[11].ending) = (true, vec![1, 2], Some(2), vec![3]);
    s
}

#[test]
fn nothing_above_a_system_runs_into_anything_else() {
    let doc = Document::new(signs());
    let views = [full(&doc), View { parts: vec![19], concert: false }, View { parts: vec![1], concert: false }];
    for (view, flow) in views.iter().flat_map(|v| FLOWS.map(|f| (v, f))) {
        let scene = Engraver::default().layout(&doc, view, flow).draw(doc.score(), Rect::EVERYTHING);
        let glyphs: Vec<&Item> = scene.items.iter().filter(|i| matches!(i.shape, Shape::Glyph { .. })).collect();
        let is = |i: &Item, signs: &[char]| matches!(i.shape, Shape::Glyph { ch, .. } if signs.contains(&ch));
        let signs: Vec<&&Item> = glyphs.iter().filter(|i| is(i, &['\u{E047}', '\u{E048}'])).collect();
        assert_eq!(signs.len(), 3, "a segno, a coda and a small one after To Coda");
        for s in signs {
            for g in glyphs.iter().filter(|g| !std::ptr::eq::<Item>(**g, *s)) {
                assert!(!bounds(s).intersects(&bounds(g)), "{:?} on {:?} in {flow:?}", s.shape, g.shape);
            }
        }
    }
}

#[test]
fn repeat_dots_stand_clear_of_the_notes_on_every_staff() {
    let (doc, plain) = (Document::new(signs()), Document::new(demo()));
    let staves = full(&doc).staves(doc.score()).len();
    for flow in FLOWS {
        let scene = |d: &Document| Engraver::default().layout(d, &full(d), flow).draw(d.score(), Rect::EVERYTHING);
        // Those after notes as well.
        let dot = |i: &&Item| matches!(i.shape, Shape::Glyph { ch: '\u{E1E7}', .. });
        let count = |s: &Scene| s.items.iter().filter(dot).count();
        let scene_with = scene(&doc);
        assert_eq!(count(&scene_with) - count(&scene(&plain)), 7 * 2 * staves);
        let dots: Vec<Rect> = scene_with.items.iter().filter(dot).map(bounds).collect();
        for n in scene_with.items.iter().filter(|i| i.elem.is_some()) {
            assert!(!dots.iter().any(|d| d.intersects(&bounds(n))), "{:?} in {flow:?}", n.elem);
        }
    }
}

#[test]
fn a_rest_of_many_measures_never_hides_a_sign() {
    let rests = |f: fn(&mut MeasureInfo)| {
        let mut s = Score::new("", vec![instrument("flute").unwrap()], 9, TimeSig::new(4, 4), Key::new(0));
        f(&mut s.measures[4]);
        let doc = Document::new(s);
        let flow = Flow::Pages { width: 120.0, height: 380.0, margin: 12.0 };
        let layout = Engraver::default().layout(&doc, &full(&doc), flow);
        let place = |m: usize| layout.measure_rect(StaffId { part: 0, staff: 0 }, m).map(|r| (r.min.x, r.min.y));
        (0..9).filter(|m| *m == 0 || place(*m) != place(m - 1)).count()
    };
    assert_eq!(rests(|_| {}), 1);
    assert_eq!(rests(|m| m.repeat_start = true), 2);
    assert_eq!(rests(|m| m.repeat_end = Some(2)), 2);
    assert_eq!(rests(|m| m.fine = true), 2);
    assert_eq!(rests(|m| m.coda = true), 2);
    assert_eq!(rests(|m| m.ending = vec![1]), 3);
}

/// Two voices with graces on both sides of every note, some with accidentals and chords.
fn graces() -> Document {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| {
        for (voice, note, small) in [(0, "E5", ["F#5", "D#5", "Bb5"]), (1, "Ab4", ["G4", "A#4", "F4"])] {
            for measure in 0..3 {
                for quarters in 0..4 {
                    let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice, at: Frac::new(quarters, 4) };
                    // The middle measure has them in one voice only.
                    if measure == 1 && voice == 1 {
                        continue;
                    }
                    t.enter(loc, Dur::new(Base::Quarter), &[note.parse().unwrap()]);
                    for after in [false, true] {
                        let count = (quarters as usize + usize::from(after)) % 4;
                        let dur = Dur::new([Base::Eighth, Base::N16, Base::N32][count % 3]);
                        t.set_graces(loc, after, |g| {
                            g.notes = small[..count].iter().map(|p| Grace::new(dur, [p.parse().unwrap()])).collect();
                            (g.slash, g.slur) = (count == 1, true);
                        });
                    }
                }
            }
        }
    });
    doc
}

#[test]
fn grace_notes_touch_nothing_and_can_be_touched() {
    let doc = graces();
    let view = full(&doc);
    for flow in [Flow::Continuous, Flow::Wrapped { width: 60.0 }] {
        let layout = Engraver::default().layout(&doc, &view, flow);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        // Heads and accidentals, shrunk a little for corners that are only empty box.
        let boxes: Vec<Rect> = scene
            .items
            .iter()
            .filter(|i| matches!(i.shape, Shape::Glyph { ch: '\u{E0A0}'..='\u{E0A4}' | '\u{E260}'..='\u{E264}', .. }))
            .map(bounds)
            .map(|b| Rect::new(b.min.x + 0.1, b.min.y + 0.1, b.max.x - 0.1, b.max.y - 0.1))
            .collect();
        assert!(boxes.len() > 60, "{}", boxes.len());
        for (i, a) in boxes.iter().enumerate() {
            for b in &boxes[..i] {
                assert!(!a.intersects(b), "{a:?} and {b:?}");
            }
        }
        for e in sounding_events(doc.score(), layout.staves()) {
            assert_eq!(layout.pick(layout.position(e).unwrap(), 0.2), Some(e));
        }
    }
}

#[test]
fn grace_notes_are_small_and_keep_their_accidentals_in_order() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
    let accidentals = |doc: &Document| -> Vec<(char, bool)> {
        let layout = Engraver::default().layout(doc, &full(doc), Flow::Continuous);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        let mut found: Vec<(f32, char, bool)> = scene
            .items
            .iter()
            .filter_map(|i| match i.shape {
                Shape::Glyph { ch: ch @ '\u{E260}'..='\u{E264}', at, size, .. } => Some((at.x, ch, size < 4.0)),
                _ => None,
            })
            .collect();
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.into_iter().map(|f| (f.1, f.2)).collect()
    };
    let grace = |p: &str| Grace::new(Dur::new(Base::N16), [p.parse().unwrap()]);
    doc.edit(|t| {
        t.enter(loc, Dur::new(Base::Half), &["F#5".parse().unwrap()]);
        t.set_graces(loc, false, |g| g.notes = vec![grace("F#5"), grace("G5")]);
        t.set_graces(loc, true, |g| g.notes = vec![grace("F#5"), grace("F5")]);
    });
    // The first grace has the sharp, the note and the next do not repeat it, and the last cancels it.
    assert_eq!(accidentals(&doc), [('\u{E262}', true), ('\u{E261}', true)]);
    doc.edit(|t| t.set_graces(loc, false, |g| g.notes.clear()));
    assert_eq!(accidentals(&doc), [('\u{E262}', false), ('\u{E261}', true)]);
}

fn ornaments() -> Document {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 6, TimeSig::new(4, 4), Key::new(-1)));
    doc.edit(|t| {
        for (voice, notes) in [(0, ["E5", "Bb5", "D6", "G5"]), (1, ["A4", "F4", "C4", "D4"])] {
            for measure in 0..6 {
                // Measures in one voice, in two, and with notes tied from one to the next.
                if voice == 1 && measure % 2 == 0 {
                    continue;
                }
                for quarter in 0..4i64 {
                    let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice, at: Frac::new(quarter, 4) };
                    let kind = OrnamentKind::ALL[(measure + quarter as usize) % 5];
                    let signs = [None, Some(-1), Some(1), Some(0)];
                    t.enter(loc, Dur::new(Base::Quarter), &[notes[quarter as usize].parse().unwrap()]);
                    let (above, below) = (signs[measure % 4], signs[(measure + 1) % 4]);
                    t.set_ornament(loc, Some(Ornament { kind, above, below, line: true }));
                }
            }
        }
    });
    doc
}

#[test]
fn ornaments_touch_neither_notes_nor_each_other() {
    let doc = ornaments();
    let sign = |c: char| matches!(c, '\u{E566}'..='\u{E568}' | '\u{E56C}' | '\u{E56D}' | '\u{EAA4}');
    for flow in [Flow::Continuous, Flow::Wrapped { width: 50.0 }] {
        let scene = Engraver::default().layout(&doc, &full(&doc), flow).draw(doc.score(), Rect::EVERYTHING);
        let glyph = |i: &Item, f: &dyn Fn(char, f32) -> bool| matches!(i.shape, Shape::Glyph { ch, size, .. } if f(ch, size));
        // Signs with their small accidentals, against heads, accidentals and stems.
        let ornaments: Vec<Rect> =
            scene.items.iter().filter(|i| glyph(i, &|c, s| sign(c) || s < 4.0 && ('\u{E260}'..='\u{E264}').contains(&c))).map(bounds).collect();
        let notes: Vec<Rect> = scene.items.iter().filter(|i| i.elem.is_some()).map(bounds).collect();
        // Measure numbers are the only words here.
        let numbers = scene.items.iter().filter(|i| matches!(i.shape, Shape::Glyph { face: Face::Italic, .. }));
        let notes: Vec<Rect> = notes.into_iter().chain(numbers.map(bounds)).collect();
        let small = |b: &Rect| Rect::new(b.min.x + 0.1, b.min.y + 0.05, b.max.x - 0.1, b.max.y - 0.05);
        assert!(ornaments.len() > 60, "{}", ornaments.len());
        for (i, a) in ornaments.iter().enumerate() {
            assert!(notes.iter().all(|n| !small(a).intersects(n)), "{a:?} in {flow:?}");
            // Waves join on to each other.
            let level = |b: &Rect| (b.min.y - a.min.y).abs() < 0.01;
            assert!(ornaments[..i].iter().all(|b| level(b) || !small(a).intersects(&small(b))), "{a:?} in {flow:?}");
        }
    }
}

#[test]
fn a_trill_line_goes_on_over_a_system_break_and_accidentals_are_as_read() {
    let mut doc = Document::new(Score::new("", vec![instrument("clarinet-bb").unwrap()], 4, TimeSig::new(4, 4), Key::new(0)));
    let loc = |measure| Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice: 0, at: Frac::ZERO };
    doc.edit(|t| {
        for m in 0..4 {
            t.enter(loc(m), Dur::new(Base::Whole), &["D5".parse().unwrap()]);
        }
        for m in 0..3 {
            t.toggle_tie(loc(m), "D5".parse().unwrap());
        }
        // To E flat, which a clarinet reads as F natural beside its E.
        t.set_ornament(loc(0), Some(Ornament { above: Some(-1), line: true, ..Ornament::new(OrnamentKind::Trill) }));
    });
    let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Wrapped { width: 24.0 });
    assert!(layout.systems() > 1);
    let scene = layout.draw(doc.score(), Rect::EVERYTHING);
    let glyphs = |wanted: char| -> Vec<Pt> {
        let at = scene.items.iter().filter_map(|i| match i.shape {
            Shape::Glyph { ch, at, .. } if ch == wanted => Some(at),
            _ => None,
        });
        at.collect()
    };
    assert_eq!(glyphs('\u{E566}').len(), 1);
    assert_eq!(glyphs('\u{E261}').len(), 1);
    let mut lines: Vec<i32> = glyphs('\u{EAA4}').iter().map(|p| p.y as i32).collect();
    lines.dedup();
    assert_eq!(lines.len(), layout.systems());
}

/// Which staves each system shows, by its first measure.
fn shown(layout: &Layout, measures: usize) -> Vec<Vec<StaffId>> {
    let on = |m: usize| layout.staves().iter().copied().filter(|s| layout.shows(*s, m)).collect::<Vec<_>>();
    let mut out: Vec<Vec<StaffId>> = Vec::new();
    let mut top = None;
    for m in 0..measures {
        let at = layout.line_at(m, 0.0).map(|r| r.min.y);
        if at != top {
            top = at;
            out.push(on(m));
        }
    }
    out
}

const PAPER: Flow = Flow::Pages { width: 270.0, height: 380.0, margin: 12.0 };

/// Four instruments, a piano among them, and four hundred measures of nothing.
fn sparse() -> Document {
    let four = ["flute", "oboe", "piano", "cello"].map(|id| instrument(id).unwrap()).to_vec();
    Document::new(Score::new("Sparse", four, 400, TimeSig::new(4, 4), Key::new(0)))
}

#[test]
fn pages_leave_out_who_rests_for_a_whole_system_after_the_first() {
    let mut doc = sparse();
    let all = doc.score().staff_ids().collect::<Vec<_>>();
    let (oboe, left) = (all[1], all[3]);
    let note = |staff, measure| Loc { staff, measure, voice: 0, at: Frac::ZERO };
    let plain = Engraver::default().layout(&doc, &full(&doc), PAPER);
    let systems = shown(&plain, 400);
    let (n, last) = (systems.len(), 399);
    assert!(n > 4 && systems.iter().all(|s| *s == all));
    doc.edit(|t| {
        t.enter(note(oboe, 200), Dur::new(Base::Quarter), &["A4".parse().unwrap()]);
        // Only the left hand of the piano.
        t.enter(note(left, last), Dur::new(Base::Quarter), &["A2".parse().unwrap()]);
        t.set_style(Style { hide_empty: true, ..Style::default() });
    });
    let mut e = Engraver::default();
    let layout = e.layout(&doc, &full(&doc), PAPER);
    let systems = shown(&layout, 400);
    assert_eq!(systems[0], all, "the first shows everyone");
    assert!(layout.shows(oboe, 200) && !layout.shows(all[0], 200));
    assert_eq!(*systems.last().unwrap(), all[2..4], "both hands, though one plays");
    assert!(systems[1..].contains(&all), "where nobody plays, everybody rests");
    // The oboe is alone where it plays.
    assert!(systems.contains(&vec![oboe]));
    // Everything drawn is where it is said to be.
    assert_eq!(layout.pick(layout.position(Elem::new(note(oboe, 200), Some("A4".parse().unwrap()))).unwrap(), 0.5).map(|e| e.loc), Some(note(oboe, 200)));
    assert!(layout.measure_rect(all[0], 200).is_none());
    layout.draw(doc.score(), Rect::EVERYTHING);
    // Only on paper.
    for flow in [Flow::Continuous, Flow::Wrapped { width: 60.0 }] {
        assert!(shown(&e.layout(&doc, &full(&doc), flow), 400).iter().all(|s| *s == all));
    }
    doc.undo();
    assert!(shown(&e.layout(&doc, &full(&doc), PAPER), 400).iter().all(|s| *s == all));
}

#[test]
fn words_and_hairpins_keep_an_empty_staff() {
    let mut doc = sparse();
    let all = doc.score().staff_ids().collect::<Vec<_>>();
    let hairpin = DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::new(30, 1) };
    doc.edit(|t| {
        t.set_style(Style { hide_empty: true, ..Style::default() });
        t.enter(Loc { staff: all[4], measure: 40, voice: 0, at: Frac::ZERO }, Dur::new(Base::Quarter), &["A2".parse().unwrap()]);
        t.add_direction(all[0], 30, Direction::new(Frac::ZERO, hairpin));
        t.add_direction(all[1], 40, Direction::new(Frac::ZERO, DirectionKind::Technique("tacet".into())));
    });
    let layout = Engraver::default().layout(&doc, &full(&doc), PAPER);
    for (staff, there) in [(all[0], true), (all[1], true), (all[2], false), (all[4], true)] {
        assert_eq!(layout.shows(staff, 40), there, "{staff:?}");
    }
}

#[test]
fn a_score_without_its_empty_staves_still_places_everything() {
    let mut doc = Document::new(demo());
    doc.edit(|t| t.set_style(Style { hide_empty: true, ..Style::default() }));
    let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Pages { width: 200.0, height: 380.0, margin: 12.0 });
    for e in sounding_events(doc.score(), layout.staves()) {
        let at = layout.position(e).unwrap_or_else(|| panic!("{e:?} is not drawn"));
        assert_eq!(layout.pick(at, 0.4).map(|f| f.loc.staff), Some(e.loc.staff), "{e:?}");
    }
}

#[test]
fn systems_that_share_a_page_fill_it_evenly() {
    let mut doc = Document::new(demo());
    let clip = doc.score().copy(&doc.score().staff_ids().collect::<Vec<_>>(), 8..12);
    doc.edit(|t| {
        t.append_measures(60);
        for i in 0..15 {
            t.paste(&clip, StaffId { part: 0, staff: 0 }, 12 + i * 4);
        }
        t.set_style(Style { hide_empty: true, ..Style::default() });
    });
    let flow = Flow::Pages { width: 233.0, height: 330.0, margin: 13.0 };
    let layout = Engraver::default().layout(&doc, &full(&doc), flow);
    let mut systems: Vec<Rect> = Vec::new();
    for m in 0..doc.score().measures.len() {
        let line = layout.line_at(m, 0.0).unwrap();
        if systems.last().is_none_or(|s| s.min.y != line.min.y) {
            systems.push(line);
        }
    }
    let mut shared = 0;
    for page in layout.pages() {
        let here: Vec<&Rect> = systems.iter().filter(|s| s.min.y > page.min.y && s.min.y < page.max.y).collect();
        assert!(here.iter().all(|s| s.max.y < page.max.y - 5.0), "{here:?} runs off {page:?}");
        for two in here.windows(2) {
            let (a, b) = (two[0].max.y - two[0].min.y, two[1].max.y - two[1].min.y);
            assert!(two[0].max.y < two[1].min.y && (a / b - 1.0).abs() < 0.1, "{a} and {b} high");
            shared += 1;
        }
    }
    assert!(shared > 1);
}

#[test]
fn a_new_key_or_time_is_announced_at_the_end_of_the_line_before() {
    let mut doc = Document::new(demo());
    doc.edit(|t| {
        t.append_measures(48);
        for m in (14..56).step_by(3) {
            t.set_key(m, Key::new([3, 0, -4, 1][m / 3 % 4]));
        }
        for m in (16..56).step_by(5) {
            t.set_time(m, TimeSig::new([3, 5, 12][m % 3], [4, 8, 8][m % 3]));
        }
        // Another movement starts after this.
        t.set_info(28, |i| i.barline = Barline::Final);
    });
    let (mut told, mut quiet) = (0, 0);
    for (parts, hide) in [(vec![5], false), (vec![5, 8, 17], false), (vec![5, 8, 17], true)] {
        doc.edit(|t| t.set_style(Style { hide_empty: hide, ..Style::default() }));
        let s = doc.score();
        for width in (60..200).step_by(9) {
            let width = width as f32;
            let view = View { parts: parts.clone(), concert: false };
            for flow in [Flow::Wrapped { width }, Flow::Pages { width, height: 400.0, margin: 2.0 }] {
                let layout = Engraver::default().layout(&doc, &view, flow);
                let scene = layout.draw(s, Rect::EVERYTHING);
                for m in 1..s.measures.len() {
                    let (a, b) = (layout.line_at(m - 1, 0.0).unwrap(), layout.line_at(m, 0.0).unwrap());
                    if a.min.y == b.min.y {
                        continue;
                    }
                    let shown: Vec<StaffId> = layout.staves().iter().copied().filter(|id| layout.shows(*id, m - 1)).collect();
                    let bar = layout.measure_rect(shown[0], m - 1).unwrap().max.x;
                    let (was, is) = (&s.measures[m - 1], &s.measures[m]);
                    let news = (was.key != is.key || was.time != is.time) && was.barline != Barline::Final;
                    for id in shown {
                        let r = layout.measure_rect(id, m - 1).unwrap();
                        let after = scene.items.iter().filter(|i| matches!(i.shape, Shape::Glyph { at, .. } if at.x > bar + 0.4 && at.y >= r.min.y - 0.6 && at.y <= r.max.y + 0.6));
                        let signs: Vec<Rect> = after.map(bounds).collect();
                        // A staff of percussion has no key to announce.
                        let expected = news && (was.time != is.time || !s.parts[id.part].instrument.is_kit());
                        assert_eq!(!signs.is_empty(), expected, "measure {} on {id:?}, {width} wide", m + 1);
                        assert!(signs.iter().all(|r| r.max.x < width - 2.0), "{signs:?} in {width}");
                    }
                    *if news { &mut told } else { &mut quiet } += 1;
                }
            }
        }
    }
    assert!(told > 50 && quiet > 50, "{told} and {quiet}");
}

#[test]
fn a_clef_inside_a_measure_stands_clear_of_the_notes() {
    let mut doc = Document::new(demo());
    let ids: Vec<StaffId> = doc.score().staff_ids().filter(|id| !doc.score().parts[id.part].instrument.is_kit()).collect();
    doc.edit(|t| {
        for (n, id) in ids.iter().enumerate() {
            for m in 0..12 {
                let onsets: Vec<Frac> = with_onsets(t.score().voice(*id, m, 0)).map(|(at, _)| at).filter(|at| !at.is_zero()).collect();
                for (k, at) in onsets.into_iter().enumerate().filter(|(k, _)| (k + n + m) % 2 == 0) {
                    t.set_clef_from(*id, m, at, [Clef::Alto, Clef::Bass, Clef::Treble, Clef::Tenor][(n + m + k) % 4]);
                    if k == 0 && m % 3 == 0 {
                        t.set_graces(Loc { staff: *id, measure: m, voice: 0, at: Frac::ZERO }, true, |g| {
                            g.notes = vec![Grace::new(Dur::new(Base::N16), [Pitch::new(Step::C, 0, 5)])];
                        });
                    }
                }
            }
        }
    });
    let s = doc.score();
    let view = View::full(s, false);
    let mut seen = 0;
    for flow in [Flow::Continuous, Flow::Wrapped { width: 140.0 }] {
        let layout = Engraver::default().layout(&doc, &view, flow);
        let scene = layout.draw(s, Rect::EVERYTHING);
        let small = |i: &&Item| matches!(i.shape, Shape::Glyph { ch, size, .. } if ('\u{E050}'..='\u{E07F}').contains(&ch) && size < 4.0);
        let heads: Vec<(Rect, Elem)> = scene.items.iter().filter_map(|i| Some((bounds(i), i.elem.filter(|e| e.pitch.is_some())?))).collect();
        for c in scene.items.iter().filter(small).map(bounds) {
            seen += 1;
            for (h, e) in &heads {
                let apart = c.max.x <= h.min.x + 0.01 || h.max.x <= c.min.x + 0.01 || c.max.y <= h.min.y || h.max.y <= c.min.y;
                assert!(apart, "{c:?} over {h:?} of {e:?}");
            }
        }
        // Where a note is drawn says what it is, in whichever clef.
        for e in sounding_events(s, layout.staves()).into_iter().filter(|e| ids.contains(&e.loc.staff)) {
            let place = layout.locate(layout.position(e).unwrap()).unwrap();
            let (_, to_written) = s.written_key(e.loc.staff.part, e.loc.measure, false);
            if place.staff == e.loc.staff {
                assert_eq!(place.written_diatonic(s, e.loc.at), e.pitch.unwrap().transpose(to_written).diatonic(), "{e:?}");
            }
        }
    }
    assert!(seen > 60, "{seen}");
}

#[test]
fn a_tie_over_a_clef_change_ends_at_its_note() {
    let mut doc = Document::new(demo());
    let id = StaffId { part: 19, staff: 0 };
    let loc = Loc { staff: id, measure: 6, voice: 0, at: Frac::ZERO };
    let half = Frac::new(1, 2);
    doc.edit(|t| {
        t.clear(&[id], 6..7);
        t.enter(loc, Dur::new(Base::Half), &[Pitch::new(Step::C, 0, 4)]);
        t.enter(Loc { at: half, ..loc }, Dur::new(Base::Half), &[Pitch::new(Step::C, 0, 4)]);
        t.toggle_tie(loc, Pitch::new(Step::C, 0, 4));
        t.set_clef_from(id, 6, half, Clef::Bass);
    });
    let s = doc.score();
    let layout = Engraver::default().layout(&doc, &View::full(s, false), Flow::Continuous);
    let elem = Elem::new(loc, Some(Pitch::new(Step::C, 0, 4)));
    let y = |at| layout.position(Elem { loc: Loc { at, ..loc }, ..elem }).unwrap().y;
    let scene = layout.draw(s, Rect::EVERYTHING);
    let tie = scene.items.iter().find_map(|i| match i.shape {
        Shape::Curve { p, .. } if i.elem == Some(elem) => Some(p),
        _ => None,
    });
    let p = tie.unwrap();
    // Middle C is far below the treble staff, and just above the bass.
    assert!(y(Frac::ZERO) - y(half) > 5.0);
    assert!((p[0].y - y(Frac::ZERO)).abs() < 0.5 && (p[3].y - y(half)).abs() < 0.5, "{p:?}");
}

#[test]
fn a_tuplet_over_several_beats_has_one_beam_and_one_number() {
    let mut doc = Document::new(demo());
    let id = StaffId { part: 19, staff: 0 };
    let dur = Dur { tuplet: Some(Tuplet::usual(5)), ..Dur::new(Base::Eighth) };
    doc.edit(|t| {
        t.clear(&[id], 6..7);
        let mut loc = Loc { staff: id, measure: 6, voice: 0, at: Frac::ZERO };
        for _ in 0..10 {
            loc = t.enter(loc, dur, &[Pitch::new(Step::C, 0, 5)]).unwrap();
        }
    });
    let s = doc.score();
    let layout = Engraver::default().layout(&doc, &View::full(s, false), Flow::Continuous);
    let r = layout.measure_rect(id, 6).unwrap();
    let scene = layout.draw(s, Rect::EVERYTHING);
    let inside = |b: Rect| b.min.x > r.min.x && b.max.x < r.max.x && b.min.y > r.min.y - 5.0 && b.max.y < r.max.y + 5.0;
    let fives = scene.items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch: '\u{E885}', .. }) && inside(bounds(i))).count();
    // Beams are the wide shapes thicker than a line.
    let beams = scene.items.iter().filter(|i| matches!(i.shape, Shape::Quad(_)) && inside(bounds(i))).map(bounds);
    let beams = beams.filter(|b| b.max.x - b.min.x > 5.0 && b.max.y - b.min.y > 0.4).count();
    assert_eq!((fives, beams), (2, 2));
}

#[test]
fn slurs_go_from_staff_to_staff_and_over_line_breaks() {
    let mut doc = Document::new(Score::new("", vec![instrument("piano").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let on = |staff, measure, q| Loc { staff: StaffId { part: 0, staff }, measure, voice: 0, at: Frac::new(q, 4) };
    let all = [on(1, 0, 0), on(0, 0, 2), on(0, 1, 2)];
    for l in all {
        doc.edit(|t| t.enter(l, Dur::new(Base::Quarter), &[Pitch::new(Step::C, 0, 5 - 2 * l.staff.staff as i8)]));
    }
    let slurs = |doc: &Document, flow| -> Vec<[Pt; 4]> {
        let layout = Engraver::default().layout(doc, &View::full(doc.score(), false), flow);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        scene.items.iter().filter_map(|i| if let Shape::Curve { p, .. } = i.shape { Some(p) } else { None }).collect()
    };
    let without = slurs(&doc, Flow::Continuous).len();
    doc.edit(|t| t.toggle_leap(all[0], all[1]));
    let one = slurs(&doc, Flow::Continuous);
    assert_eq!(one.len(), without + 1);
    // Up from the lower staff to the upper.
    let p = one.last().unwrap();
    assert!(p[0].x < p[3].x && p[0].y > p[3].y + 5.0, "{p:?}");
    doc.edit(|t| t.toggle_leap(all[0], all[1]));

    // In two halves where there is a line between.
    doc.edit(|t| t.toggle_leap(all[0], all[2]));
    assert_eq!(slurs(&doc, Flow::Wrapped { width: 24.0 }).len(), without + 2);
}

#[test]
fn beams_follow_the_groups_of_a_time_signature() {
    let id = StaffId { part: 0, staff: 0 };
    let beams = |time: TimeSig| {
        let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 1, time, Key::new(0)));
        doc.edit(|t| {
            let mut loc = Loc { staff: id, measure: 0, voice: 0, at: Frac::ZERO };
            for _ in 0..(time.len() / Frac::new(1, 8)).num() {
                loc = t.enter(loc, Dur::new(Base::Eighth), &[Pitch::new(Step::C, 0, 5)]).unwrap();
            }
        });
        let layout = Engraver::default().layout(&doc, &View::full(doc.score(), false), Flow::Continuous);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        let stems: Vec<Rect> = scene.items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch: '\u{E0A4}', .. })).map(bounds).collect();
        let all = scene.items.iter().filter(|i| matches!(i.shape, Shape::Quad(_))).map(bounds).filter(|b| b.max.x - b.min.x > 1.0 && b.max.y - b.min.y > 0.3);
        let mut all: Vec<Rect> = all.collect();
        all.sort_by(|a, b| a.min.x.total_cmp(&b.min.x));
        all.iter().map(|b| stems.iter().filter(|h| h.max.x > b.min.x - 0.2 && h.min.x < b.max.x + 0.2).count()).collect::<Vec<_>>()
    };
    let grouped = |beats, unit, g: &str| TimeSig::new(beats, unit).grouped(g.parse().unwrap(), true).unwrap();
    assert_eq!(beams(TimeSig::new(5, 8)), [3, 2]);
    assert_eq!(beams(grouped(5, 8, "2+3")), [2, 3]);
    assert_eq!(beams(TimeSig::new(7, 8)), [2, 2, 3]);
    assert_eq!(beams(grouped(8, 8, "3+2+3")), [3, 2, 3]);
    assert_eq!(beams(TimeSig::new(4, 4)), [4, 4]);
    assert_eq!(beams(TimeSig::new(5, 4)), [2, 2, 2, 2, 2]);
    assert_eq!(beams(grouped(5, 4, "3+2")), [2, 2, 2, 4]);
    assert_eq!(beams(TimeSig::new(6, 8)), [3, 3]);
}

/// Eighth notes with two verses under them, loud and with words above, over several systems.
fn sung() -> Document {
    let staff = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("", vec![instrument("soprano").unwrap(), instrument("violin").unwrap()], 12, TimeSig::new(4, 4), Key::new(0)));
    let mut at = Loc { staff, measure: 0, voice: 0, at: Frac::ZERO };
    let words = [("strength", Follow::Space), ("a", Follow::Hyphen), ("through", Follow::Hyphen), ("I", Follow::Space), ("long", Follow::Line)];
    for i in 0..96 {
        let here = at;
        let pitch = Pitch::from_diatonic(28 + i % 13, 0);
        at = doc.edit(|t| t.enter(here, Dur::new(Base::Eighth), &[pitch])).unwrap_or(here);
        let i = i as usize;
        doc.edit(|t| {
            if i % 7 < 5 {
                let (text, follow) = words[i % 7];
                t.set_syllable(here, 0, Some((text, follow)));
                t.set_syllable(here, 1, Some((words[(i + 2) % 5].0, Follow::Space)));
            }
            if i.is_multiple_of(9) {
                t.set_dynamic(here, Some(Dynamic::Ff));
            }
        });
    }
    doc
}

#[test]
fn words_under_notes_touch_neither_each_other_nor_anything_else() {
    let doc = sung();
    for flow in [Flow::Continuous, Flow::Pages { width: 110.0, height: 170.0, margin: 8.0 }] {
        let layout = Engraver::default().layout(&doc, &full(&doc), flow);
        // Every syllable, found by feeling for it below its note.
        let mut boxes: BTreeMap<(usize, Frac, u8), (f32, f32, f32)> = BTreeMap::new();
        let size = layout.size();
        for y in 0..(size.y * 3.0) as i32 {
            for x in 0..(size.x * 5.0) as i32 {
                let p = pt(x as f32 / 5.0, y as f32 / 3.0);
                if let Some((loc, verse)) = layout.pick_syllable(p, 0.0) {
                    let b = boxes.entry((loc.measure, loc.at, verse)).or_insert((p.x, p.x, p.y));
                    *b = (b.0.min(p.x), b.1.max(p.x), b.2.max(p.y));
                }
            }
        }
        assert_eq!(boxes.len(), 2 * (0..96).filter(|i| i % 7 < 5).count());
        for verse in 0..2 {
            let line: Vec<_> = boxes.iter().filter(|b| b.0.2 == verse).map(|b| b.1).collect();
            for w in line.windows(2).filter(|w| (w[0].2 - w[1].2).abs() < 0.1) {
                assert!(w[1].0 - w[0].1 > 0.3, "{:?} runs into {:?}", w[0], w[1]);
            }
        }
        // Dynamics are above the staff, and the violin's staff is clear of both verses.
        for ((measure, _, _), b) in &boxes {
            let tops = [0, 1].map(|part| layout.staff_top(StaffId { part, staff: 0 }, *measure).unwrap());
            assert!(b.2 > tops[0] + 6.0 && b.2 < tops[1], "{b:?} is not between {tops:?}");
        }
    }
}

#[test]
fn hyphens_and_lines_go_on_over_a_system_break() {
    let staff = StaffId { part: 0, staff: 0 };
    let start = |measure| Loc { staff, measure, voice: 0, at: Frac::ZERO };
    let marks = |follow: Follow, end: usize| {
        let mut doc = Document::new(Score::new("", vec![instrument("soprano").unwrap()], 6, TimeSig::new(4, 4), Key::new(0)));
        for m in 0..6 {
            doc.edit(|t| t.enter(start(m), Dur::new(Base::Whole), &[Pitch::new(Step::C, 0, 5)]));
        }
        let plain = |doc: &Document| {
            let layout = Engraver::default().layout(doc, &full(doc), Flow::Wrapped { width: 24.0 });
            let below = |i: &Item| bounds(i).min.y;
            let tops: Vec<f32> = (0..6).map(|m| layout.staff_top(staff, m).unwrap()).collect();
            let scene = layout.draw(doc.score(), Rect::new(0.0, 0.0, 1000.0, 1000.0));
            // What is written on the line of the words, by system.
            let mut found: BTreeMap<i32, usize> = BTreeMap::new();
            for i in &scene.items {
                if let Some(top) = tops.iter().find(|t| (5.2..8.0).contains(&(below(i) - *t))) {
                    *found.entry(*top as i32).or_default() += 1;
                }
            }
            found
        };
        let before = plain(&doc);
        assert!(before.is_empty(), "{before:?}");
        doc.edit(|t| t.set_syllable(start(0), 0, Some(("O", follow))));
        doc.edit(|t| t.set_syllable(start(end), 0, Some(("O", Follow::Space))));
        plain(&doc).len()
    };
    let systems = marks(Follow::Hyphen, 5);
    assert!(systems >= 3, "{systems}");
    assert_eq!(marks(Follow::Line, 5), systems);
}

#[test]
fn letters_of_many_languages_can_be_printed() {
    let nothing = glyph(Face::Roman, '漢');
    assert!(nothing.bounds.is_some(), "a letter that is missing shows as a box");
    assert!(glyph(Face::Roman, '\u{200B}').bounds.is_none());
    for face in [Face::Roman, Face::Italic, Face::Bold] {
        let box_ = glyph(face, '漢');
        for c in "Příliš žluťoučký kůň — Zażółć gęślą jaźń — Árvíztűrő — Ștefan — İğne — Šķērsām — Господи, помилуй ѣ — Đường".chars() {
            let g = glyph(face, c);
            assert!(c == ' ' || g.bounds.is_some() && g.outline != box_.outline, "{face:?} has no {c}");
        }
    }
}

#[test]
fn a_change_of_instrument_is_announced_and_brings_its_key() {
    let get = |id: &str| instrument(id).unwrap();
    let mut doc = Document::new(Score::new("", vec![get("oboe"), get("clarinet-bb")], 8, TimeSig::new(4, 4), Key::new(0)));
    let id = StaffId { part: 1, staff: 0 };
    for m in [0, 1, 4, 5] {
        let loc = Loc { staff: id, measure: m, voice: 0, at: Frac::ZERO };
        doc.edit(|t| t.enter(loc, Dur::new(Base::Whole), &["C5".parse().unwrap()]));
    }
    doc.edit(|t| t.set_instrument(1, 4, get("clarinet-a")));
    let shown = |doc: &Document, view: &View| {
        let layout = Engraver::default().layout(doc, view, Flow::Continuous);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        let x = |m: usize| layout.measure_rect(id, m).unwrap().min.x;
        let flats = scene.items.iter().filter_map(|i| match i.shape {
            Shape::Glyph { ch: '\u{E260}' | '\u{E262}', at, .. } => Some(at),
            _ => None,
        });
        let letters = scene.items.iter().filter_map(|i| match i.shape {
            Shape::Glyph { face: Face::Roman, ch, .. } if ch != ' ' => Some(ch),
            _ => None,
        });
        (letters.collect::<String>(), flats.filter(|p| p.x > x(4)).map(|p| p.y > layout.staff_tops()[layout.staff_tops().len() - 1] - 2.0).collect::<Vec<_>>())
    };
    // Written in D major in two sharps before, and in E flat in three flats from there.
    let (words, signs) = shown(&doc, &full(&doc));
    assert_eq!((words.matches("ClarinetinA").count(), words.matches("toClarinetinA").count()), (2, 1), "{words}");
    assert_eq!(signs, [true; 3], "only on its own staff");
    let part = View { parts: vec![1], concert: false };
    assert_eq!(shown(&doc, &part).1, [true; 3]);
    // A drum has one line, and barlines as tall as it.
    let lines = |doc: &Document| {
        let layout = Engraver::default().layout(doc, &part, Flow::Continuous);
        layout.draw(doc.score(), Rect::EVERYTHING).items.len()
    };
    let before = lines(&doc);
    doc.edit(|t| t.set_instrument(1, 4, get("triangle")));
    assert_ne!(lines(&doc), before);
}

#[test]
fn four_voices_keep_out_of_each_others_way() {
    let notes = [["G5", "E5", "C5", "A4"], ["C5", "D5", "C5", "B4"], ["C5", "C5", "D5", "D5"], ["F5", "A4", "B4", "G4"]];
    let durs = [Base::Half, Base::Quarter, Base::Eighth, Base::Whole];
    for used in [0b1111, 0b0111, 0b1011, 0b1101, 0b1110, 0b0101, 0b1010] {
        for (row, notes) in notes.iter().enumerate() {
            let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
            let voices: Vec<usize> = (0..VOICES).filter(|v| used >> v & 1 == 1).collect();
            doc.edit(|t| {
                for &voice in &voices {
                    let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice, at: Frac::ZERO };
                    t.enter(loc, Dur::new(durs[(voice + row) % 4]), &[notes[voice].parse().unwrap()]);
                }
            });
            let scene = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous).draw(doc.score(), Rect::EVERYTHING);
            // Heads and rests that start together, by voice.
            let mut heads: Vec<(usize, bool, Rect)> = Vec::new();
            for i in &scene.items {
                if let (Shape::Glyph { ch, .. }, Some(e)) = (&i.shape, i.elem)
                    && matches!(*ch, '\u{E0A0}'..='\u{E0FF}' | '\u{E4E0}'..='\u{E4FF}')
                {
                    let b = bounds(i);
                    heads.push((e.loc.voice, e.pitch.is_some(), Rect::new(b.min.x + 0.1, b.min.y + 0.1, b.max.x - 0.1, b.max.y - 0.1)));
                }
            }
            for (n, a) in heads.iter().enumerate() {
                for b in heads[..n].iter().filter(|b| b.0 != a.0) {
                    assert!(!a.2.intersects(&b.2), "voices {used:04b}, row {row}: {a:?} on {b:?}");
                }
            }
            // The first and third have their stems up.
            for i in &scene.items {
                if let (Shape::Quad(_), Some(e)) = (&i.shape, i.elem)
                    && let Some(h) = heads.iter().find(|h| h.0 == e.loc.voice && h.1)
                {
                    let up = bounds(i).min.y < h.2.min.y - 1.0;
                    assert_eq!(up, e.loc.voice % 2 == 0, "voices {used:04b}, row {row}: {}", e.loc.voice);
                }
            }
        }
    }
}

#[test]
fn chord_symbols_stand_on_one_line_with_room_between() {
    let mut doc = Document::new(Score::new("", vec![instrument("clarinet-bb").unwrap()], 4, TimeSig::new(4, 4), Key::new(0)));
    let staff = StaffId { part: 0, staff: 0 };
    doc.edit(|t| {
        for measure in 0..3 {
            for q in 0..4 {
                let at = Frac::new(q, 4);
                let kind = DirectionKind::Chord("Ebmaj7#11/Bb".parse().unwrap());
                t.add_direction(staff, measure, Direction::new(at, kind));
                // Low and high notes, a long one, and then nothing at all.
                if measure == 0 || measure == 1 && q == 0 {
                    let dur = Dur::new(if measure == 0 { Base::Quarter } else { Base::Whole });
                    t.enter(Loc { staff, measure, voice: 0, at }, dur, &[["C4", "G6"][q as usize % 2].parse().unwrap()]);
                }
            }
        }
        t.add_direction(staff, 0, Direction::new(Frac::ZERO, DirectionKind::Technique("solo".into())));
    });
    let scene = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous).draw(doc.score(), Rect::EVERYTHING);
    let mut marks: BTreeMap<(usize, usize), Rect> = BTreeMap::new();
    for i in &scene.items {
        let Some(MarkId::Direction(id)) = i.mark else { continue };
        let b = bounds(i);
        let r = marks.entry((id.measure, id.index)).or_insert(b);
        *r = Rect::new(r.min.x.min(b.min.x), r.min.y.min(b.min.y), r.max.x.max(b.max.x), r.max.y.max(b.max.y));
    }
    assert_eq!(marks.len(), 13);
    let all: Vec<&Rect> = marks.values().collect();
    for (n, a) in all.iter().enumerate() {
        assert!(all[..n].iter().all(|b| !a.intersects(b)), "{n}: {all:?}");
    }
    let heads = scene.items.iter().filter(|i| i.elem.is_some()).map(bounds);
    assert!(heads.clone().all(|h| all.iter().all(|m| !m.intersects(&h))));
    // As a clarinet reads them, a tone higher: F.
    let first = scene.items.iter().find(|i| matches!(i.mark, Some(MarkId::Direction(d)) if (d.measure, d.index) == (0, 0))).unwrap();
    assert!(matches!(first.shape, Shape::Glyph { ch: 'F', .. }));
}

#[test]
fn dashes_after_a_change_of_tempo_go_on_to_where_it_ends() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 24, TimeSig::new(4, 4), Key::new(0)));
    let pitch = "C5".parse().unwrap();
    doc.edit(|t| {
        for measure in 0..24 {
            for q in 0..4 {
                t.enter(Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice: 0, at: Frac::new(q, 4) }, Dur::new(Base::Quarter), &[pitch]);
            }
        }
        let rit = Gradual { text: "rit.".into(), faster: false, len: Frac::new(12, 1), to: None };
        t.set_info(2, |i| i.set_pace(Frac::new(1, 4), Pace::Gradual(rit)));
        t.set_info(12, |i| i.set_pace(Frac::new(1, 2), Pace::Back("a tempo".into())));
    });
    // Dashes are the thin level lines above the staff.
    let dashes = |flow: Flow| {
        let l = Engraver::default().layout(&doc, &full(&doc), flow);
        let scene = l.draw(doc.score(), Rect::EVERYTHING);
        let lines = scene.items.iter().filter_map(|i| match i.shape {
            Shape::Quad([_, a, b, _]) if a.y == b.y && (b.x - a.x - 1.0).abs() < 0.01 && i.elem.is_none() => Some((a, b)),
            _ => None,
        });
        let heads: Vec<Rect> = scene.items.iter().filter(|i| i.elem.is_some() && matches!(i.shape, Shape::Glyph { .. })).map(bounds).collect();
        (lines.collect::<Vec<_>>(), heads)
    };
    let (one, heads) = dashes(Flow::Continuous);
    let (first, last) = (one[0].0.x, one[one.len() - 1].1.x);
    // It ends with "a tempo", though it was to last longer.
    assert!(first > heads[9].min.x && first < heads[11].max.x, "{first}");
    assert!(last < heads[50].min.x && last > heads[48].min.x, "{last}");
    let (wrapped, _) = dashes(Flow::Wrapped { width: 90.0 });
    let mut lines: Vec<i32> = wrapped.iter().map(|d| (d.0.y * 10.0) as i32).collect();
    lines.dedup();
    assert!(lines.len() > 1, "on each line of music");
}

#[test]
fn lines_and_pages_end_where_they_are_told_to() {
    let mut doc = Document::new(Score::new("", ["flute", "piano"].map(|i| instrument(i).unwrap()).to_vec(), 40, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| {
        t.set_turn(None, 2, Some(Turn::Line));
        t.set_turn(None, 4, Some(Turn::Page));
        // In the middle of a long rest.
        t.set_turn(Some(1), 24, Some(Turn::Page));
    });
    let pages = Flow::Pages { width: 120.0, height: 170.0, margin: 8.0 };
    let place = |view: &View, flow: Flow| {
        let l = Engraver::default().layout(&doc, view, flow);
        let staff = l.staves()[0];
        let sheets = l.pages();
        // The page and the height of each measure.
        let tops: Vec<Option<(usize, f32)>> = (0..40).map(|m| {
            let r = l.measure_rect(staff, m)?;
            Some((sheets.iter().position(|p| p.min.y <= r.min.y && r.max.y <= p.max.y).unwrap_or(0), r.min.y))
        }).collect();
        (tops.into_iter().map(|t| t.unwrap_or((99, 0.0))).collect::<Vec<_>>(), l.turns().count())
    };
    let (score, turns) = place(&full(&doc), pages);
    assert_eq!(turns, 2);
    assert_eq!((score[0], score[2].0), (score[2], 0));
    assert!(score[3].1 > score[2].1 && score[3].0 == 0 && score[4] == score[3]);
    assert_eq!(score[5].0, 1);
    let one = |part| View { parts: vec![part], concert: false };
    let (piano, turns) = place(&one(1), pages);
    assert_eq!((piano[24].0, piano[25].0, turns), (0, 1, 1));
    assert_eq!(place(&one(0), pages).1, 0);
    // Only on paper.
    assert_eq!(place(&full(&doc), Flow::Continuous).1, 0);
    assert_eq!(place(&one(1), Flow::Wrapped { width: 60.0 }).1, 0);
}

#[test]
fn an_octave_line_brings_high_notes_down_onto_the_staff() {
    let id = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 30, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| {
        for m in 0..30 {
            let loc = Loc { staff: id, measure: m, voice: 0, at: Frac::ZERO };
            t.enter(loc, Dur::new(Base::Whole), &["C7".parse().unwrap()]);
        }
    });
    let flow = Flow::Wrapped { width: 60.0 };
    let mut engraver = Engraver::default();
    let heights = |doc: &Document, engraver: &mut Engraver| -> Vec<f32> {
        let l = engraver.layout(doc, &full(doc), flow);
        (0..30).map(|m| {
            let loc = Loc { staff: id, measure: m, voice: 0, at: Frac::ZERO };
            l.position(Elem::new(loc, Some("C7".parse().unwrap()))).unwrap().y - l.staff_top(id, m).unwrap()
        }).collect()
    };
    let before = heights(&doc, &mut engraver);
    let kind = DirectionKind::Octave { octaves: 1, len: Frac::new(20, 1) };
    doc.edit(|t| t.add_direction(id, 2, Direction::new(Frac::ZERO, kind)));
    // Measures laid out before are not used again where the line changes them.
    let after = heights(&doc, &mut engraver);
    let moved: Vec<usize> = (0..30).filter(|m| after[*m] == before[*m] + 3.5).collect();
    assert_eq!(moved, (2..22).collect::<Vec<_>>());
    assert!((0..30).all(|m| moved.contains(&m) || after[m] == before[m]));
    let l = engraver.layout(&doc, &full(&doc), flow);
    // A point there means the note that sounds.
    let at = l.position(Elem::new(Loc { staff: id, measure: 5, voice: 0, at: Frac::ZERO }, Some("C7".parse().unwrap()))).unwrap();
    assert_eq!(l.locate(at).unwrap().written_diatonic(doc.score(), Frac::ZERO), "C7".parse::<Pitch>().unwrap().diatonic());
    // Said again on each system it goes on in, in brackets.
    let glyphs = |c: char| l.draw(doc.score(), Rect::EVERYTHING).items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch, .. } if ch == c)).count();
    assert!(glyphs('\u{E511}') > 2);
    assert_eq!(glyphs('\u{E51A}'), glyphs('\u{E511}') - 1);
}

#[test]
fn a_cue_is_small_named_and_in_the_part_only() {
    let i = ["flute", "clarinet-bb", "cello"].map(|i| instrument(i).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("", i, 6, TimeSig::new(4, 4), Key::new(0)));
    let staff = |part| StaffId { part, staff: 0 };
    let cello = View { parts: vec![2], concert: false };
    let quarter = |measure, n| Loc { staff: staff(0), measure, voice: 0, at: Frac::new(n, 4) };
    doc.edit(|t| {
        for (m, n) in [(2, 0), (2, 1), (3, 0)] {
            t.enter(quarter(m, n), Dur::new(Base::Quarter), &["C6".parse().unwrap()]);
        }
    });
    // Every glyph drawn, and its size.
    let glyphs = |d: &Document, v: &View| -> Vec<(char, f32, Pt, bool)> {
        let scene = Engraver::default().layout(d, v, Flow::Continuous).draw(d.score(), Rect::EVERYTHING);
        let glyph = |i: &Item| match i.shape {
            Shape::Glyph { ch, size, at, .. } => Some((ch, size, at, i.elem.is_some())),
            _ => None,
        };
        scene.items.iter().filter_map(glyph).collect()
    };
    let heads = |g: &[(char, f32, Pt, bool)]| g.iter().filter(|g| g.0 == '\u{E0A4}').map(|g| (g.1, g.3)).collect::<Vec<_>>();
    let text = |g: &[(char, f32, Pt, bool)]| g.iter().map(|g| g.0).collect::<String>();
    let score = glyphs(&doc, &full(&doc));
    assert_eq!(heads(&glyphs(&doc, &cello)), []);
    doc.edit(|t| t.set_cue(staff(2), 0..6, Some(staff(0))));
    assert_eq!(glyphs(&doc, &full(&doc)), score);
    let part = glyphs(&doc, &cello);
    // Small, and no part of what the cello plays.
    assert_eq!(heads(&part).len(), 3);
    assert!(heads(&part).iter().all(|h| h.0 < 4.0 && !h.1));
    assert_eq!(text(&part).matches("Flute").count(), 1, "{}", text(&part));

    let mut engraver = Engraver::default();
    let layout = engraver.layout(&doc, &cello, Flow::Continuous);
    let r = layout.measure_rect(staff(2), 2).unwrap();
    assert_eq!(layout.pick(pt((r.min.x + r.max.x) / 2.0, r.min.y + 1.0), 6.0), None);
    // What is written in the score is what is shown.
    doc.edit(|t| t.clear(&[staff(0)], 3..4));
    assert_eq!(heads(&glyphs(&doc, &cello)).len(), 2);
    let again = engraver.layout(&doc, &cello, Flow::Continuous).draw(doc.score(), Rect::EVERYTHING);
    assert_eq!(again.items.len(), Engraver::default().layout(&doc, &cello, Flow::Continuous).draw(doc.score(), Rect::EVERYTHING).items.len());
}

#[test]
fn marks_for_the_upper_voice_stand_over_the_staff() {
    let mut doc = Document::new(Score::new("", vec![instrument("horn-f").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let id = StaffId { part: 0, staff: 0 };
    let at = |voice, n| Loc { staff: id, measure: 0, voice, at: Frac::new(n, 4) };
    doc.edit(|t| {
        for n in 0..4 {
            t.enter(at(0, n), Dur::new(Base::Quarter), &["C5".parse().unwrap()]);
            t.enter(at(1, n), Dur::new(Base::Quarter), &["C4".parse().unwrap()]);
        }
        t.set_dynamic(at(0, 0), Some(Dynamic::P));
        t.set_dynamic(at(1, 0), Some(Dynamic::F));
        for (shape, above) in [(Hairpin::Crescendo, true), (Hairpin::Diminuendo, false)] {
            t.add_direction(id, 0, Direction { above, ..Direction::new(Frac::ZERO, DirectionKind::Hairpin { words: None, shape, len: Frac::new(3, 4) }) });
        }
    });
    let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous);
    let top = layout.staff_top(id, 0).unwrap();
    let scene = layout.draw(doc.score(), Rect::EVERYTHING);
    let dynamic = |d| scene.items.iter().find(|i| matches!(i.shape, Shape::Glyph { ch, .. } if ch == dynamic_glyph(d))).map(bounds).unwrap();
    let hair = |index| layout.mark_rect(DirectionId { staff: id, measure: 0, index }).unwrap();
    for (index, loud) in [Dynamic::P, Dynamic::F].into_iter().enumerate() {
        let (h, d) = (hair(index), dynamic(loud));
        let over = index == 0;
        assert!(if over { h.max.y < top && d.max.y < top } else { h.min.y > top + 4.0 && d.min.y > top + 4.0 });
        // It starts after its own dynamic.
        assert!(h.min.x > d.max.x && h.min.x < d.max.x + 2.0);
    }
}

#[test]
fn a_mark_moved_by_hand_leaves_the_rest_alone() {
    let mut doc = Document::new(demo());
    let ids: Vec<MarkId> = {
        let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        let mut all: Vec<MarkId> = scene.items.iter().filter_map(|i| i.mark).filter(|m| !matches!(m, MarkId::Slur(_) | MarkId::Heading(_))).collect();
        all.dedup();
        all
    };
    // A dynamic that belongs to a note, and a mark of the staff.
    let note = *ids.iter().find(|i| matches!(i, MarkId::Dynamic(_))).unwrap();
    let staff = *ids.iter().find(|i| matches!(i, MarkId::Direction(_))).unwrap();
    for id in [note, staff] {
        let rects = |doc: &Document, view: &View| {
            let layout = Engraver::default().layout(doc, view, Flow::Continuous);
            ids.iter().map(|i| layout.mark_rect(*i)).collect::<Vec<_>>()
        };
        let part = match id {
            MarkId::Dynamic(l) => l.staff.part,
            MarkId::Direction(d) => d.staff.part,
            MarkId::Slur(_) | MarkId::Heading(_) => unreachable!(),
        };
        let alone = View { parts: vec![part], concert: false };
        let (before, before_alone) = (rects(&doc, &full(&doc)), rects(&doc, &alone));
        doc.edit(|t| t.move_mark(id, false, [15, 5]));
        for (i, (a, b)) in before.iter().zip(rects(&doc, &full(&doc))).enumerate() {
            let (a, b) = (a.unwrap(), b.unwrap());
            let (dx, dy) = (b.min.x - a.min.x, b.min.y - a.min.y);
            let expected = if ids[i] == id { (1.5, -0.5) } else { (0.0, 0.0) };
            assert!((dx - expected.0).abs() < 1e-3 && (dy - expected.1).abs() < 1e-3, "{:?} {dx} {dy}", ids[i]);
        }
        // The part has a place of its own for it.
        assert_eq!(before_alone, rects(&doc, &alone));
        doc.edit(|t| t.move_mark(id, true, [0, -20]));
        let i = ids.iter().position(|x| *x == id).unwrap();
        let (a, b) = (before_alone[i].unwrap(), rects(&doc, &alone)[i].unwrap());
        assert!((b.min.y - a.min.y - 2.0).abs() < 1e-3 && (b.min.x - a.min.x).abs() < 1e-3);
        assert_eq!(doc.score().moved(id), Some(Moved { score: [15, 5], part: [0, -20] }));
        assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    }
}

#[test]
fn an_empty_pickup_shows_the_rests_it_has_room_for() {
    let violin = vec![instrument("violin").unwrap()];
    let mut doc = Document::new(Score::new("", violin, 3, TimeSig::new(4, 4), Key::new(0)));
    let mut e = Engraver::default();
    let mut rests = |doc: &Document| {
        let view = full(doc);
        let layout = e.layout(doc, &view, Flow::Continuous);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        let count = |c: char| scene.items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch, .. } if ch == c)).count();
        // Whole, half and quarter.
        ['\u{E4E3}', '\u{E4E4}', '\u{E4E5}'].map(count)
    };
    assert_eq!(rests(&doc), [3, 0, 0]);
    doc.edit(|t| t.set_length(0, Frac::new(3, 4)));
    assert_eq!(rests(&doc), [2, 1, 1]);
}

#[test]
fn stems_beams_and_slurs_go_where_they_are_put() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let on = |n: i64| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(n, 8) };
    doc.edit(|t| {
        for n in 0..8 {
            t.enter(on(n), Dur::new(Base::Eighth), &["A4".parse().unwrap()]);
        }
        t.toggle_slur(on(0), on(3));
    });
    let layout = |doc: &Document| Engraver::default().layout(doc, &full(doc), Flow::Continuous);
    let stem = |doc: &Document, n: i64| {
        let (up, mates) = layout(doc).stem(on(n)).unwrap();
        (up, mates.len())
    };
    let slur = |doc: &Document| -> [Pt; 4] {
        let scene = layout(doc).draw(doc.score(), Rect::EVERYTHING);
        scene.items.iter().find_map(|i| if let Shape::Curve { p, .. } = i.shape { Some(p) } else { None }).unwrap()
    };
    assert_eq!([0, 3, 4].map(|n| stem(&doc, n)), [(true, 4); 3]);
    let under = slur(&doc);
    assert!(under[1].y > under[0].y);

    doc.edit(|t| t.set_stem(on(1), Some(Way::Down)));
    assert_eq!([0, 3, 4].map(|n| stem(&doc, n)), [(false, 4), (false, 4), (true, 4)], "one takes its beam along");
    doc.edit(|t| t.set_slur_way(SlurId::Slur(on(0)), Some(Way::Down)));
    let below = slur(&doc);
    assert!(below[1].y > below[0].y && below[0].y > under[0].y, "beyond the stems");
    let pulled = Bend { start: [0, 5], end: [-10, 0], middle: -15 };
    doc.edit(|t| t.bend_slur(SlurId::Slur(on(0)), true, pulled));
    let after = slur(&doc);
    let by: Vec<(f32, f32)> = below.iter().zip(&after).map(|(a, b)| (b.x - a.x, a.y - b.y)).collect();
    for ((x, up), want) in by.into_iter().zip([(0.0, 0.5), (0.0, -1.5), (-1.0, -2.0), (-1.0, 0.0)]) {
        assert!((x - want.0).abs() + (up - want.1).abs() < 1e-3, "{x} {up}");
    }

    doc.edit(|t| t.set_beaming(on(2), Beaming::Apart));
    assert_eq!([0, 2, 3].map(|n| stem(&doc, n)), [(false, 2), (true, 2), (true, 2)]);
    doc.edit(|t| t.set_beaming(on(4), Beaming::Together));
    assert_eq!([2, 5, 7].map(|n| stem(&doc, n).1), [6; 3]);
    let s = doc.score();
    assert_eq!(from_json(&to_json(s)).unwrap(), *s);
}

#[test]
fn headings_move_one_by_one_and_go_by_themselves() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap(), instrument("oboe").unwrap()], 6, TimeSig::new(4, 4), Key::new(0)));
    let half = Frac::new(1, 2);
    doc.edit(|t| {
        t.set_info(0, |i| {
            i.tempo = Some(Tempo { text: "Adagio".into(), quarters: 60.0 });
            i.rehearsal = Some("A".into());
            i.set_pace(half, Pace::Back("a tempo".into()));
        });
        t.set_info(5, |i| i.fine = true);
    });
    let boxes = |doc: &Document| Engraver::default().layout(doc, &full(doc), Flow::Continuous).headings().collect::<Vec<_>>();
    let before = boxes(&doc);
    let at = |measure, heading| HeadingId { measure, heading };
    let pace = Heading::Pace { at: half, gradual: false };
    let all = [at(0, Heading::Rehearsal), at(0, Heading::Tempo), at(0, pace), at(5, Heading::Fine)];
    assert_eq!(before.iter().map(|b| b.0).collect::<Vec<_>>(), all, "a mark at the end of many empty measures is about the last");
    for id in all {
        doc.edit(|t| t.move_mark(MarkId::Heading(id), false, [20, 10]));
        for (a, b) in before.iter().zip(boxes(&doc)) {
            let by = if a.0 == id { (2.0, -1.0) } else { (0.0, 0.0) };
            assert!((b.1.min.x - a.1.min.x - by.0).abs() + (b.1.min.y - a.1.min.y - by.1).abs() < 1e-3, "{id:?} {:?}", a.0);
        }
        assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
        doc.edit(|t| t.set_info(id.measure, |i| i.remove(id.heading)));
        assert!(doc.score().measures[id.measure].moved.is_empty());
        doc.undo();
        doc.undo();
    }
    assert_eq!(boxes(&doc), before);
}

#[test]
fn staves_moved_by_hand_take_those_below_along() {
    let names = ["flute", "oboe", "violin"].map(|i| instrument(i).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("", names, 40, TimeSig::new(4, 4), Key::new(0)));
    let oboe = StaffId { part: 1, staff: 0 };
    let pages = Flow::Pages { width: 200.0, height: 280.0, margin: 12.0 };
    // How far down each staff is at a measure, from the first.
    let gaps = |doc: &Document, flow, m| {
        let l = Engraver::default().layout(doc, &full(doc), flow);
        let y = [0, 1, 2].map(|part| l.staff_handle(StaffId { part, staff: 0 }, m).unwrap().y);
        [y[1] - y[0], y[2] - y[1]]
    };
    let near = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-3;
    let [a, b] = gaps(&doc, pages, 0);
    doc.edit(|t| t.set_room(oboe, None, false, 25));
    for (flow, m) in [(pages, 0), (pages, 39), (Flow::Continuous, 0)] {
        assert!(near(gaps(&doc, flow, m), [a + 2.5, b]));
    }
    // On one line of the page only, wherever on that line the measure is.
    doc.edit(|t| t.set_room(oboe, Some(1), false, 10));
    assert!(near(gaps(&doc, pages, 0), [a + 3.5, b]) && near(gaps(&doc, pages, 39), [a + 2.5, b]));
    assert!(near(gaps(&doc, Flow::Continuous, 0), [a + 2.5, b]));
    // It doesn't go over the one before.
    doc.edit(|t| t.set_room(oboe, None, false, -9999));
    assert_eq!(doc.score().room(oboe, None).score, -500);
    assert!(near(gaps(&doc, pages, 0), [5.0, b]));
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    // The part doesn't know of it, and undoing puts it back.
    (0..3).for_each(|_| assert!(doc.undo()));
    assert!(near(gaps(&doc, pages, 0), [a, b]));
}

#[test]
fn a_pickup_is_beamed_and_rests_as_the_end_of_a_measure() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 3, TimeSig::new(6, 8), Key::new(0)));
    let mut e = Engraver::default();
    let mut beams = |doc: &Document| {
        let layout = e.layout(doc, &full(doc), Flow::Continuous);
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        // How many notes there are under each beam, and 1 for each flag, from left to right.
        let glyphs = |some: [char; 2]| scene.items.iter().filter(move |i| matches!(i.shape, Shape::Glyph { ch, .. } if some.contains(&ch)));
        let heads: Vec<f32> = glyphs(['\u{E0A4}'; 2]).map(|i| (bounds(i).min.x + bounds(i).max.x) / 2.0).collect();
        let quads = scene.items.iter().filter(|i| matches!(i.shape, Shape::Quad(_))).map(bounds).filter(|b| b.max.x - b.min.x > 1.0 && b.max.y - b.min.y > 0.4);
        let mut under: Vec<(f32, usize)> = quads.map(|b| (b.min.x, heads.iter().filter(|x| (b.min.x - 1.0..b.max.x + 1.0).contains(x)).count())).collect();
        under.extend(glyphs(['\u{E240}', '\u{E241}']).map(|i| (bounds(i).min.x, 1)));
        under.sort_by(|a, b| a.0.total_cmp(&b.0));
        under.into_iter().map(|u| u.1).collect::<Vec<_>>()
    };
    let at = |measure, n| Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice: 0, at: Frac::new(n, 8) };
    let eighths = |doc: &mut Document, n: i64| doc.edit(|t| (0..n).for_each(|i| { t.enter(at(0, i), Dur::new(Base::Eighth), &["C5".parse().unwrap()]); }));
    // Four eighths before the barline are one and three.
    doc.edit(|t| t.set_length(0, Frac::new(4, 8)));
    eighths(&mut doc, 4);
    assert_eq!(beams(&doc), [1, 3]);
    // The same in a measure that is whole are three and one.
    doc.undo();
    doc.undo();
    eighths(&mut doc, 4);
    assert_eq!(beams(&doc), [3, 1]);
    doc.undo();

    // A pickup of five has two of the first beat, and all of the second.
    doc.edit(|t| t.set_length(0, Frac::new(5, 8)));
    eighths(&mut doc, 5);
    assert_eq!(beams(&doc), [2, 3]);
}

#[test]
fn fingers_stand_over_the_right_hand_and_under_the_left() {
    let piano = instrument("piano").unwrap();
    let mut doc = Document::new(Score::new("", vec![piano], 1, TimeSig::new(4, 4), Key::new(0)));
    let at = |staff| Loc { staff: StaffId { part: 0, staff }, measure: 0, voice: 0, at: Frac::ZERO };
    let p = |s: &str| s.parse::<Pitch>().unwrap();
    doc.edit(|t| {
        t.enter(at(0), Dur::new(Base::Whole), &[p("C5"), p("E5"), p("G5")]);
        t.enter(at(1), Dur::new(Base::Whole), &[p("C3"), p("G3")]);
        for (n, k) in [("C5", 1), ("E5", 3), ("G5", 5)] {
            t.set_finger(at(0), None, p(n), Finger::new(k));
        }
        t.set_finger(at(1), None, p("C3"), Finger::new(5));
        t.set_finger(at(1), None, p("G3"), Finger::new(1));
    });
    let l = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous);
    let scene = l.draw(doc.score(), Rect::EVERYTHING);
    let mut fingers: Vec<(f32, u32)> = scene.items.iter().filter_map(|i| match i.shape {
        Shape::Glyph { ch, at, .. } if ('\u{ED10}'..='\u{ED15}').contains(&ch) => Some((at.y, ch as u32 - 0xED10)),
        _ => None,
    }).collect();
    fingers.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(fingers.iter().map(|f| f.1).collect::<Vec<_>>(), [5, 3, 1, 1, 5]);
    let tops = [0, 1].map(|staff| l.staff_top(StaffId { part: 0, staff }, 0).unwrap());
    assert!(fingers[2].0 < tops[0] && fingers[3].0 > tops[1] + 4.0);
}

#[test]
fn a_condensed_score_never_mixes_shared_staves_with_their_own_on_one_line() {
    let mut players = vec![instrument("flute").unwrap(); 2];
    number(players.iter_mut());
    let measures = 40;
    let mut doc = Document::new(Score::new("", players, measures, TimeSig::new(4, 4), Key::new(0)));
    let mut whole = |part, measure, voice, pitch: &str| {
        let loc = Loc { staff: StaffId { part, staff: 0 }, measure, voice, at: Frac::ZERO };
        doc.edit(|t| t.enter(loc, Dur::new(Base::Whole), &[pitch.parse().unwrap()]));
    };
    for m in 0..measures {
        whole(0, m, 0, "E5");
        whole(1, m, 0, "C5");
    }
    // Two voices for the second player, which has no room beside the first.
    whole(1, 15, 1, "A4");
    let flow = Flow::Pages { width: 120.0, height: 170.0, margin: 8.0 };
    let (condensed, layout) = Engraver::default().condensed(doc.score(), false, flow);
    let shows = |part, m| layout.shows(StaffId { part, staff: 0 }, m);
    for m in 0..measures {
        assert_eq!([shows(1, m), shows(2, m)], [!shows(0, m); 2], "measure {m}");
        let left = |m, part| layout.measure_rect(StaffId { part, staff: 0 }, m).map(|r| r.min.y);
        if m > 0 && shows(0, m) != shows(0, m - 1) {
            assert!(left(m, usize::from(!shows(0, m))) > left(m - 1, usize::from(!shows(0, m - 1))), "measure {m} starts a line");
        }
    }
    assert!(shows(1, 15) && shows(0, 0) && shows(0, measures - 1));
    assert!(condensed.score().check().is_ok());
    assert_eq!([0, 1, 2].map(|p| layout.source(p)), [0, 0, 1]);
}

#[test]
fn ties_of_two_voices_curve_away_from_each_other() {
    let i = vec![instrument("violin").unwrap()];
    let mut doc = Document::new(Score::new("", i, 1, TimeSig::new(4, 4), Key::new(0)));
    let staff = StaffId { part: 0, staff: 0 };
    let pitches = ["C5", "A4"].map(|p| p.parse::<Pitch>().unwrap());
    for (voice, pitch) in pitches.into_iter().enumerate() {
        for half in 0..2 {
            let loc = Loc { staff, measure: 0, voice, at: Frac::new(half, 2) };
            doc.edit(|t| t.enter(loc, Dur::new(Base::Half), &[pitch]));
        }
        let first = Loc { staff, measure: 0, voice, at: Frac::ZERO };
        doc.edit(|t| t.toggle_tie(first, pitch));
    }
    let scene = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous).draw(doc.score(), Rect::EVERYTHING);
    // How far down the middle of each is from its ends.
    let bend = |pitch| {
        let tie = scene.items.iter().find(|i| matches!(i.shape, Shape::Curve { .. }) && i.elem.is_some_and(|e| e.pitch == Some(pitch)));
        let Shape::Curve { p, .. } = tie.unwrap().shape else { unreachable!() };
        p[1].y - p[0].y
    };
    assert!(bend(pitches[0]) < -0.1 && bend(pitches[1]) > 0.1);
}

#[test]
fn a_beam_goes_from_staff_to_staff() {
    let mut doc = Document::new(Score::new("", vec![instrument("harp").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)));
    let on = |staff, measure, n| Loc { staff: StaffId { part: 0, staff }, measure, voice: 0, at: Frac::new(n, 8) };
    let mut engraver = Engraver::default();
    doc.edit(|t| {
        for measure in 0..3 {
            for (n, name) in ["C2", "G3", "E4", "C6"].into_iter().enumerate() {
                t.enter(on(1, measure, n as i64), Dur::new(Base::Eighth), &[name.parse().unwrap()]);
            }
        }
        t.enter(on(0, 0, 0), Dur::new(Base::Half), &["G5".parse().unwrap()]);
        t.set_dynamic(on(0, 0, 0), Some(Dynamic::F));
        t.toggle_slur(on(1, 0, 0), on(1, 0, 3));
    });
    engraver.layout(&doc, &full(&doc), Flow::Continuous);
    doc.edit(|t| {
        for measure in 0..2 {
            t.set_cross(on(1, measure, 2), -1);
            t.set_cross(on(1, measure, 3), -1);
        }
        // This one keeps all its stems up.
        (0..4).for_each(|n| t.set_stem(on(1, 1, n), Some(Way::Up)));
    });
    let l = engraver.layout(&doc, &full(&doc), Flow::Continuous);
    let scene = l.draw(doc.score(), Rect::EVERYTHING);
    // What was kept from before the change is no longer used.
    let fresh = Engraver::default().layout(&doc, &full(&doc), Flow::Continuous);
    assert_eq!(scene.items.len(), fresh.draw(doc.score(), Rect::EVERYTHING).items.len());
    let stem = |measure, n| l.stem(on(1, measure, n)).map(|(up, mates)| (up, mates.len())).unwrap();
    assert_eq!([0, 1, 2, 3].map(|n| stem(0, n)), [(true, 4), (true, 4), (false, 4), (false, 4)]);
    assert_eq!([0, 1, 2, 3].map(|n| stem(1, n)), [(true, 4); 4]);
    // The notes are on their staves, and every stem is long enough to be one.
    let top = |staff, measure| l.staff_top(StaffId { part: 0, staff }, measure).unwrap();
    let y = |measure, n| {
        let loc = on(1, measure, n);
        l.position(Elem::new(loc, doc.score().event(loc).unwrap().top())).unwrap().y
    };
    assert_eq!(y(0, 2) - top(0, 0), 4.0, "E4 on the lowest line of the upper staff");
    assert_eq!(y(0, 0) - top(1, 0), 6.0, "C2 under the lower one");
    for measure in 0..2 {
        for n in 0..4 {
            let loc = on(1, measure, n);
            let long = scene.items.iter().find_map(|i| match i.shape {
                Shape::Quad(q) if i.elem.is_some_and(|e| e.loc == loc) && (q[0].x - q[2].x).abs() < 0.2 => Some((q[0].y - q[2].y).abs()),
                _ => None,
            });
            assert!(long.unwrap() > 2.0, "stem {n} of {measure}: {long:?}");
        }
    }
}

#[test]
fn a_fermata_over_a_barline_is_over_every_staff_and_ends_a_long_rest() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap(), instrument("piano").unwrap()], 6, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| t.set_info(2, |i| i.fermata = Some(Articulation::Fermata)));
    let s = doc.score();
    let signs = |view: &View| {
        let layout = Engraver::default().layout(&doc, view, Flow::Continuous);
        let items = layout.draw(s, Rect::EVERYTHING).items;
        items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch: '\u{E4C0}', .. })).map(bounds).collect::<Vec<_>>()
    };
    let all = signs(&View::full(s, false));
    assert_eq!(all.len(), 3);
    assert!(all.windows(2).all(|w| w[0].min.x == w[1].min.x && w[0].max.y < w[1].min.y), "{all:?}");
    // It isn't lost inside the long rest that a part has here.
    assert_eq!(signs(&View { parts: vec![0], concert: false }).len(), 1);
}

#[test]
fn one_rest_stands_for_every_voice_that_rests_alike() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let at = |measure, voice, n: i64| Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice, at: Frac::new(n, 4) };
    let quarter = Dur::new(Base::Quarter);
    doc.edit(|t| {
        t.enter(at(0, 0, 0), quarter, &["G5".parse().unwrap()]);
        t.enter(at(0, 2, 0), quarter, &["E4".parse().unwrap()]);
        t.enter(at(1, 0, 0), quarter, &["G5".parse().unwrap()]);
        t.enter(at(1, 2, 3), quarter, &["E4".parse().unwrap()]);
        // Whoever has it, it is over the one there is.
        t.toggle_articulation(at(0, 2, 1), Articulation::Fermata);
    });
    let s = doc.score();
    let items = Engraver::default().layout(&doc, &View::full(s, false), Flow::Continuous).draw(s, Rect::EVERYTHING).items;
    let rests = |m: usize| -> Vec<Rect> {
        let is = |i: &&Item| matches!(i.shape, Shape::Glyph { ch: '\u{E4E3}'..='\u{E4E6}', .. }) && i.elem.is_some_and(|e| e.loc.measure == m);
        items.iter().filter(is).map(bounds).collect()
    };
    let count = |v| s.voice(StaffId { part: 0, staff: 0 }, 0, v).iter().filter(|e| e.is_rest()).count();
    assert_eq!((count(0), count(2)), (2, 2));
    assert_eq!(rests(0).len(), 2);
    // Both voices rest in the next measure too, but not for the same time.
    assert_eq!(rests(1).len(), 4);
    let signs = items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch: '\u{E4C0}' | '\u{E4C1}', .. })).map(bounds).collect::<Vec<_>>();
    assert_eq!(signs.len(), 1);
    assert!(signs[0].max.y < rests(0)[0].min.y && signs[0].min.x < rests(0)[0].max.x && signs[0].max.x > rests(0)[0].min.x);
}

#[test]
fn a_silent_measure_can_have_a_fermata_and_is_not_lost_in_a_long_rest() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap(), instrument("oboe").unwrap()], 5, TimeSig::new(4, 4), Key::new(0)));
    let staff = |part| StaffId { part, staff: 0 };
    let sign = |doc: &Document, parts: Vec<usize>| {
        let layout = Engraver::default().layout(doc, &View { parts, concert: false }, Flow::Pages { width: 200.0, height: 200.0, margin: 10.0 });
        layout.draw(doc.score(), Rect::EVERYTHING).items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch: '\u{E4C6}', .. })).count()
    };
    doc.edit(|t| { t.set_fermata(staff(0), 2, Some(Articulation::LongFermata)); });
    assert_eq!((sign(&doc, vec![0, 1]), sign(&doc, vec![0]), sign(&doc, vec![1])), (1, 1, 0));
    // It is about the rest, so not there while something is played.
    doc.edit(|t| { t.enter(Loc { staff: staff(0), measure: 2, voice: 0, at: Frac::ZERO }, Dur::new(Base::Whole), &["G5".parse().unwrap()]); });
    assert_eq!(sign(&doc, vec![0]), 0);
    assert!(!{ let mut fits = true; doc.edit(|t| fits = t.set_fermata(staff(0), 2, None)); fits });
}

#[test]
fn a_shared_staff_leads_back_to_the_players_on_it() {
    let mut players: Vec<Instrument> = ["flute", "horn-f", "horn-f", "horn-f", "horn-f", "tuba", "violin"].iter().map(|i| instrument(i).unwrap()).collect();
    number(players.iter_mut());
    let mut doc = Document::new(Score::new("", players, 2, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| t.set_sharing(1, Sharing::With(3)));
    let (made, l) = Engraver::default().condensed(doc.score(), false, Flow::Pages { width: 200.0, height: 200.0, margin: 10.0 });
    let name = |s: &Score, p: usize| s.parts[p].instrument.name.clone();
    // Each staff is of whom it says, but for the two that are shared, which are of the first there.
    let wrong: Vec<(String, String)> = (0..made.score().parts.len()).map(|p| (name(made.score(), p), name(doc.score(), l.source(p)))).filter(|(a, b)| a != b).collect();
    assert_eq!(wrong, [("Horn in F 1.3", "Horn in F 1"), ("Horn in F 2.4", "Horn in F 2")].map(|(a, b)| (a.to_string(), b.to_string())));
}

#[test]
fn a_harmonic_has_a_hollow_diamond_over_its_note() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let at = |measure| Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice: 0, at: Frac::ZERO };
    doc.edit(|t| {
        for (m, base) in [(0, Base::Whole), (1, Base::Quarter)] {
            t.enter(at(m), Dur::new(base), &["C5".parse().unwrap()]);
            t.set_harmonic(at(m), true);
        }
    });
    let layout = Engraver::default().layout(&doc, &View::full(doc.score(), false), Flow::Continuous);
    let scene = layout.draw(doc.score(), Rect::EVERYTHING);
    let find = |ch: char| scene.items.iter().find_map(|i| if let Shape::Glyph { ch: c, at, .. } = i.shape && c == ch { Some(at) } else { None });
    let (note, diamond) = (find('\u{E0A2}').unwrap(), find('\u{E0D8}').unwrap());
    assert!(diamond.x > note.x + 0.1 && diamond.y < note.y, "{note:?} {diamond:?}");
    assert!(find('\u{E0D9}').is_some(), "hollow, though a quarter");
}

#[test]
fn a_cresc_with_dashes_is_said_again_on_the_next_system() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 40, TimeSig::new(4, 4), Key::new(0)));
    let id = StaffId { part: 0, staff: 0 };
    doc.edit(|t| {
        for measure in 0..40 {
            for n in 0..4 {
                t.enter(Loc { staff: id, measure, voice: 0, at: Frac::new(n, 4) }, Dur::new(Base::Quarter), &["C5".parse().unwrap()]);
            }
        }
        t.add_direction(id, 0, Direction::new(Frac::ZERO, DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: Frac::new(30, 1), words: Some("cresc.".into()) }));
    });
    let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Wrapped { width: 100.0 });
    let scene = layout.draw(doc.score(), Rect::EVERYTHING);
    let marked: Vec<_> = scene.items.iter().filter(|i| matches!(i.mark, Some(MarkId::Direction(_)))).collect();
    let said: String = marked.iter().filter_map(|i| if let Shape::Glyph { ch, .. } = i.shape { Some(ch) } else { None }).collect();
    let again = said.strip_prefix("cresc.").unwrap();
    assert!(again.len() > 8 && again.replace("(cresc.)", "").is_empty(), "{said}");
    assert!(marked.len() > said.len() + said.len() / 2, "dashes between");
}

#[test]
fn the_ends_of_a_line_are_where_it_is_drawn() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 40, TimeSig::new(4, 4), Key::new(0)));
    let id = StaffId { part: 0, staff: 0 };
    doc.edit(|t| {
        for measure in 0..40 {
            t.enter(Loc { staff: id, measure, voice: 0, at: Frac::ZERO }, Dur::new(Base::Half), &["C5".parse().unwrap()]);
        }
        t.add_direction(id, 1, Direction::new(Frac::new(1, 2), DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: Frac::new(20, 1), words: None }));
    });
    let layout = Engraver::default().layout(&doc, &full(&doc), Flow::Wrapped { width: 100.0 });
    let [a, b] = layout.line_ends(DirectionId { staff: id, measure: 1, index: 0 }).unwrap();
    assert!(b.y > a.y + 10.0, "on another system");
    assert_eq!(layout.moment_near(doc.score(), id, a), Some((1, Frac::new(1, 2))));
    assert_eq!(layout.moment_near(doc.score(), id, b), Some((21, Frac::new(1, 2))));
    // Beats count too, where nothing starts.
    let x = layout.x_of(21, Frac::new(3, 4)).unwrap();
    assert_eq!(layout.moment_near(doc.score(), id, pt(x, b.y)), Some((21, Frac::new(3, 4))));
}

#[test]
fn a_divided_section_has_its_second_staff_only_where_it_divides() {
    let strings = ["violin", "viola"].map(|id| instrument(id).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("Divisi", strings, 40, TimeSig::new(4, 4), Key::new(2)));
    let first = StaffId { part: 0, staff: 0 };
    let c: Vec<Pitch> = vec!["C5".parse().unwrap()];
    doc.edit(|t| (0..40).for_each(|measure| { t.enter(Loc { staff: first, measure, voice: 0, at: Frac::ZERO }, Dur::new(Base::Quarter), &c); }));
    let mut e = Engraver::default();
    let view = full(&doc);
    let plain = e.layout(&doc, &view, PAPER);
    let second = doc.edit(|t| t.divide(first, 1..3)).unwrap();
    let layout = e.layout(&doc, &view, PAPER);

    // Only the line in which it divides has the staff, and that only for those measures.
    let lines = shown(&layout, 40);
    assert!(lines.len() > 1 && lines.len() >= shown(&plain, 40).len());
    let there: Vec<usize> = (0..40).filter(|m| layout.shows(second, *m)).collect();
    assert_eq!(there, [1, 2]);
    assert!(layout.measure_rect(second, 0).is_none() && layout.measure_rect(second, 2).is_some());
    // Its lines go no farther, and it starts with a clef and key of its own.
    let (r, end) = (layout.measure_rect(second, 1).unwrap(), layout.measure_rect(second, 2).unwrap());
    let scene = layout.draw(doc.score(), Rect::new(0.0, 0.0, layout.size().x, layout.size().y));
    let across: Vec<Rect> = scene.items.iter().map(bounds).filter(|b| (b.min.y - r.min.y).abs() < 0.2 && b.max.y - b.min.y < 0.3 && b.max.x - b.min.x > 5.0).collect();
    assert!(!across.is_empty() && across.iter().all(|b| b.min.x > r.min.x - 0.2 && b.max.x < end.max.x + 0.2), "{across:?}");
    let signs = |id| { let r = layout.measure_rect(id, 1).unwrap(); scene.items.iter().filter(|i| i.elem.is_none() && matches!(i.shape, Shape::Glyph { .. })).map(bounds).filter(|b| b.min.x > r.min.x && b.max.x < r.min.x + 7.0 && b.max.y > r.min.y && b.min.y < r.max.y).count() };
    assert_eq!((signs(first), signs(second)), (0, 3));
    // Touching where it isn't finds the staff above or below.
    let below = pt(layout.measure_rect(first, 0).unwrap().min.x + 8.0, r.min.y + 1.0);
    assert_ne!(layout.locate(below).unwrap().staff, second);

    // It looks the same laid out afresh, and as before once they play together again.
    let same = |a: &Layout, b: &Layout, s: &Score| {
        let all = |l: &Layout| format!("{:?}", l.draw(s, Rect::new(0.0, 0.0, l.size().x, l.size().y)).items);
        all(a) == all(b)
    };
    assert!(same(&layout, &Engraver::default().layout(&doc, &view, PAPER), doc.score()));
    doc.edit(|t| t.unite(0, 1..3));
    assert!(same(&plain, &e.layout(&doc, &view, PAPER), doc.score()));
}

#[test]
fn a_part_shows_where_it_divides_although_nobody_plays() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 20, TimeSig::new(4, 4), Key::new(0)));
    let second = doc.edit(|t| t.divide(StaffId { part: 0, staff: 0 }, 8..10)).unwrap();
    let layout = Engraver::default().layout(&doc, &View { parts: vec![0], concert: false }, PAPER);
    assert!(layout.shows(second, 8) && !layout.shows(second, 7) && !layout.shows(second, 10));
    let (a, b) = (layout.measure_rect(second, 8).unwrap(), layout.measure_rect(StaffId { staff: 0, ..second }, 7).unwrap());
    assert!(a.min.x >= b.max.x - 0.1, "not part of the rest before it");
}

#[test]
fn a_sign_for_two_measures_is_on_the_barline_and_they_stay_on_one_line() {
    let id = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 40, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| {
        t.enter(Loc { staff: id, measure: 0, voice: 0, at: Frac::ZERO }, Dur::new(Base::Whole), &["C5".parse().unwrap()]);
        assert!(t.repeat_before(&[id], 2..40, 2));
    });
    for width in [60.0, 70.0, 83.0, 91.0] {
        let layout = Engraver::default().layout(&doc, &View::full(doc.score(), false), Flow::Pages { width, height: 200.0, margin: 5.0 });
        let rect = |m| layout.measure_rect(id, m).unwrap();
        // The second of a pair begins where the first ends.
        assert!((2..40).step_by(2).all(|m| (rect(m).max.x - rect(m + 1).min.x).abs() < 0.1 && rect(m).min.y == rect(m + 1).min.y), "{width}");
        let scene = layout.draw(doc.score(), Rect::EVERYTHING);
        let signs: Vec<f32> = scene.items.iter().filter(|i| matches!(i.shape, Shape::Glyph { ch: '\u{E501}', .. })).map(|i| (bounds(i).min.x + bounds(i).max.x) / 2.0).collect();
        assert_eq!(signs.len(), 19);
        assert!(signs.iter().zip((2..40).step_by(2)).all(|(x, m)| (x - rect(m).max.x).abs() < 0.3), "{width}");
    }
}
