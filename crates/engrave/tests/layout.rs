//! Exercises layout through the same calls the app makes.

use engrave::*;
use score::*;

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
                    out.extend(e.notes.iter().map(|n| Elem { loc, pitch: Some(n.pitch) }));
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
    const VIOLIN: StaffId = StaffId { part: 18, staff: 0 };
    fn at(measure: usize) -> Loc {
        Loc { staff: VIOLIN, measure, voice: 0, at: Frac::new(1, 2) }
    }
    type Edit = Box<dyn Fn(&mut Tx)>;
    let edits: Vec<Edit> = vec![
        Box::new(|t| { t.enter(at(1), Dur::new(Base::Whole), &["C5".parse().unwrap()]); }),
        Box::new(|t| t.set_clef(VIOLIN, 3, Some(Clef::Bass))),
        Box::new(|t| t.set_key(2, Key::new(-5))),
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
            assert_eq!(place.written_diatonic(s), e.pitch.unwrap().transpose(to_written).diatonic());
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
