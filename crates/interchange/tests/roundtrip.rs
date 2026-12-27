use interchange::{Import, from_musicxml, to_musicxml};
use score::*;

fn back(s: &Score) -> Import {
    from_musicxml(to_musicxml(s).as_bytes()).expect("reads its own output")
}

/// Wraps measures of one part in a document.
fn doc(measures: &str) -> String {
    format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>Flute</part-name></score-part></part-list>\
         <part id=\"P1\">{measures}</part></score-partwise>"
    )
}

const START: &str = "<attributes><divisions>2</divisions><key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time>\
                     <clef><sign>G</sign><line>2</line></clef></attributes>";

fn note(step: &str, duration: u32, kind: &str, more: &str) -> String {
    format!("<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>{duration}</duration><voice>1</voice><type>{kind}</type>{more}</note>")
}

#[test]
fn an_orchestral_score_survives_the_trip() {
    let s = demo();
    let i = back(&s);
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.header, s.header);
    assert_eq!(i.score.measures, s.measures);
    for (a, b) in i.score.parts.iter().zip(&s.parts) {
        assert_eq!(a.instrument, b.instrument);
        for (n, (x, y)) in a.staves.iter().zip(&b.staves).enumerate() {
            for (m, (x, y)) in x.measures.iter().zip(&y.measures).enumerate() {
                assert_eq!(x, y, "{} staff {n} measure {}", a.instrument.name, m + 1);
            }
        }
    }
    assert_eq!(i.score.parts.len(), s.parts.len());
}

#[test]
fn every_instrument_and_key_survives() {
    for fifths in -7..=7 {
        let mut s = Score::new("Keys", catalog().collect(), 1, TimeSig::new(4, 4), Key::new(fifths));
        for p in &mut s.parts {
            let notes = [Step::C, Step::F, Step::G, Step::B].map(|step| {
                let pitch = Pitch::new(step, Key::new(fifths).alter(step), 4);
                let pitch = p.instrument.nearest_drum(pitch.diatonic(), None).map_or(pitch, |d| d.at);
                Event::chord(Dur::new(Base::Quarter), vec![Note::new(pitch)])
            });
            p.staves[0].measures[0].voices[0] = notes.to_vec();
        }
        let i = back(&s);
        assert_eq!(i.score, s, "{fifths} fifths");
    }
}

#[test]
fn text_is_escaped() {
    let mut s = Score::new("Tom & \"Jerry\" <1>", vec![instrument("flute").unwrap()], 1, TimeSig::new(4, 4), Key::new(0));
    s.header.composer = "Dvořák".into();
    assert_eq!(back(&s).score.header, s.header);
}

#[test]
fn what_cannot_be_kept_is_reported() {
    let wedge = "<direction><direction-type><wedge type=\"crescendo\"/></direction-type></direction>";
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{wedge}{}</measure>", note("C", 8, "whole", "<notations><fermata/><arpeggiate/><non-arpeggiate type=\"top\"/></notations>"))).as_bytes()).unwrap();
    assert_eq!(i.lost.len(), 2);
    assert!(i.lost.iter().any(|l| l.contains("brackets")) && i.lost.iter().any(|l| l.contains("hairpin")));
    assert_eq!(i.score.parts[0].staves[0].measures[0].voices[0].len(), 1);
}

#[test]
fn marks_survive_wherever_they_stand() {
    let mut doc = Document::new(Score::new("", vec![instrument("harp").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)));
    let f = Frac::new;
    let low = StaffId { part: 0, staff: 1 };
    let high = StaffId { part: 0, staff: 0 };
    let mark = |at, kind| Direction::new(at, kind);
    let pin = |shape, len| DirectionKind::Hairpin { words: None, shape, len };
    doc.edit(|t| {
        let loc = |staff, measure, at| Loc { staff, measure, voice: 0, at };
        let p = |s: &str| s.parse::<Pitch>().unwrap();
        // Under rests, in the middle of a long note, over barlines, meeting, and up to the end.
        t.enter(loc(low, 1, f(0, 1)), "1/1".parse().unwrap(), &[p("C3")]);
        t.add_direction(low, 0, mark(f(3, 4), pin(Hairpin::Crescendo, f(1, 2))));
        t.add_direction(low, 1, mark(f(1, 4), pin(Hairpin::Diminuendo, f(1, 1))));
        t.add_direction(high, 1, mark(f(1, 3), pin(Hairpin::Diminuendo, f(5, 3))));
        t.add_direction(low, 1, mark(f(5, 8), DirectionKind::Technique("près de la table".into())));
        t.add_direction(low, 1, mark(f(5, 8), DirectionKind::Expression("poco <f>".into())));
        t.add_direction(high, 2, mark(f(0, 1), DirectionKind::Technique("à 2 & \"div.\"".into())));
        // Dynamics on a rest and during a long note.
        t.add_direction(high, 2, mark(f(1, 2), DirectionKind::Dynamic(Dynamic::Pppp)));
        t.add_direction(low, 1, mark(f(1, 4), DirectionKind::Dynamic(Dynamic::Sfp)));
        t.enter(loc(high, 0, f(0, 1)), "1/2".parse().unwrap(), &[p("C5")]);
        t.set_tremolo(loc(high, 0, f(0, 1)), 2);
        t.enter(loc(high, 0, f(1, 2)), "1/4".parse().unwrap(), &[p("C5"), p("E5")]);
        t.enter(loc(high, 0, f(3, 4)), "1/4".parse().unwrap(), &[p("D5")]);
        assert!(t.join_tremolo(loc(high, 0, f(1, 2)), 3));
    });
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(&i.score, doc.score());
}

#[test]
fn marks_are_read_as_other_programs_write_them() {
    let direction = |attributes: &str, inner: &str, more: &str| {
        format!("<direction {attributes}><direction-type>{inner}</direction-type>{more}</direction>")
    };
    let pair = |t: &str| {
        format!(
            "<time-modification><actual-notes>2</actual-notes><normal-notes>1</normal-notes></time-modification>\
             <notations><ornaments><tremolo type=\"{t}\">3</tremolo></ornaments></notations>"
        )
    };
    let bar = [
        START.to_string(),
        direction("placement=\"above\"", "<words>pizz.</words>", ""),
        direction("", "<words font-style=\"italic\">dolce</words>", "<offset>1</offset>"),
        direction("", "<wedge type=\"crescendo\"/>", ""),
        note("C", 2, "half", &pair("start")),
        note("E", 2, "half", &pair("stop")),
        direction("", "<wedge type=\"stop\"/>", ""),
        note("G", 4, "half", "<notations><ornaments><tremolo>3</tremolo></ornaments></notations>"),
    ];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{}</measure>", bar.concat())).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let m = &i.score.parts[0].staves[0].measures[0];
    assert_eq!(m.directions, [
        Direction::new(Frac::ZERO, DirectionKind::Technique("pizz.".into())),
        Direction::new(Frac::ZERO, DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::new(1, 2) }),
        Direction::new(Frac::new(1, 8), DirectionKind::Expression("dolce".into())),
    ]);
    let v = &m.voices[0];
    assert_eq!((v.len(), v[0].dur, v[0].tremolo, v[0].alternate.len()), (2, Dur::new(Base::Half), 3, 1));
    assert_eq!((v[1].dur, v[1].tremolo, v[1].alternate.len()), (Dur::new(Base::Half), 3, 0));
}

#[test]
fn every_dynamic_survives_the_trip() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 5, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| {
        for (i, d) in Dynamic::ALL.into_iter().enumerate() {
            let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: i / 4, voice: 0, at: Frac::new(i as i64 % 4, 4) };
            t.enter(loc, "1/4".parse().unwrap(), &["C5".parse().unwrap()]);
            t.set_dynamic(loc, Some(d));
        }
    });
    let i = back(doc.score());
    assert_eq!((&i.score, i.lost.len()), (doc.score(), 0));
}

#[test]
fn dynamics_go_on_the_note_they_are_nearly_under_and_otherwise_stand_alone() {
    let dynamic = |d: &str, offset: i32| {
        format!("<direction><direction-type><dynamics><{d}/></dynamics></direction-type><offset>{offset}</offset></direction>")
    };
    let start = START.replace("<divisions>2<", "<divisions>16<");
    // Two divisions before the note, then half way through it.
    let bar = [start, dynamic("p", 0), dynamic("p", 0), note("C", 32, "half", ""), dynamic("sfzp", -1), note("D", 32, "half", ""), dynamic("fz", -16)];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{}</measure>", bar.concat())).as_bytes()).unwrap();
    let m = &i.score.parts[0].staves[0].measures[0];
    assert_eq!(m.voices[0].iter().map(|e| e.dynamic).collect::<Vec<_>>(), [Some(Dynamic::P), Some(Dynamic::Sfp)]);
    assert_eq!(m.directions, [Direction::new(Frac::new(3, 4), DirectionKind::Dynamic(Dynamic::Fz))]);
    assert_eq!(i.lost, Vec::<String>::new());
}

#[test]
fn slurs_of_two_voices_with_the_same_number_are_told_apart() {
    let slur = |kind: &str| format!("<notations><slur number=\"1\" type=\"{kind}\"/></notations>");
    let second = |s: String| s.replace("<voice>1<", "<voice>2<");
    let back = "<backup><duration>8</duration></backup>".to_string();
    let bars = [
        "<measure number=\"1\">".into(), START.into(), note("G", 8, "whole", &slur("start")), back.clone(),
        second(note("C", 4, "half", &slur("start"))), second(note("D", 4, "half", &slur("stop"))), "</measure><measure number=\"2\">".into(),
        note("A", 8, "whole", &slur("stop")), back, second(note("E", 8, "whole", "")), "</measure>".into(),
    ];
    let i = from_musicxml(doc(&bars.concat()).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let ends = |measure: usize, voice: usize| {
        let v = &i.score.parts[0].staves[0].measures[measure].voices[voice];
        v.iter().map(|e| (e.slur_start, e.slur_end)).collect::<Vec<_>>()
    };
    assert_eq!((ends(0, 0), ends(1, 0)), (vec![(true, false)], vec![(false, true)]));
    assert_eq!(ends(0, 1), [(true, false), (false, true)]);
}

#[test]
fn slurs_inside_and_across_others_are_kept() {
    let slur = |kinds: &[(&str, u8)]| {
        let all: String = kinds.iter().map(|(t, n)| format!("<slur number=\"{n}\" type=\"{t}\"/>")).collect();
        format!("<notations>{all}</notations>")
    };
    let read = |marks: [&[(&str, u8)]; 4]| {
        let notes: String = marks.iter().map(|m| note("C", 2, "quarter", &slur(m))).collect();
        from_musicxml(doc(&format!("<measure number=\"1\">{START}{notes}</measure>")).as_bytes()).unwrap()
    };
    let staff = StaffId { part: 0, staff: 0 };
    let all = |i: &Import| {
        let beat = |p: Place| (p.1 * Frac::new(4, 1)).num();
        [false, true].map(|phrase| i.score.slurs(staff, 0, phrase).into_iter().map(|(a, b)| (beat(a), beat(b))).collect::<Vec<_>>())
    };
    let inside = read([&[("start", 1), ("start", 2)], &[("stop", 2), ("start", 2)], &[("stop", 2)], &[("stop", 1)]]);
    assert_eq!(all(&inside), [vec![(0, 1), (1, 2)], vec![(0, 3)]]);
    let across = read([&[("start", 1)], &[("start", 2)], &[("stop", 1)], &[("stop", 2)]]);
    assert_eq!(all(&across), [vec![(1, 3)], vec![(0, 2)]]);
    for i in [&inside, &across] {
        assert_eq!(i.lost, Vec::<String>::new());
        assert_eq!(back(&i.score).score, i.score);
    }
    let three = read([&[("start", 1), ("start", 2), ("start", 3)], &[("stop", 3)], &[("stop", 2)], &[("stop", 1)]]);
    assert_eq!(three.lost, ["slurs inside two others (1)"]);
}

#[test]
fn hairpins_written_twice_or_overlapping_are_sorted_out() {
    let wedge = |t: &str| format!("<direction><direction-type><wedge type=\"{t}\"/></direction-type></direction>");
    let back = "<backup><duration>8</duration></backup>";
    let second = |s: String| s.replace("<voice>1<", "<voice>2<");
    let read = |parts: &[String]| from_musicxml(doc(&format!("<measure number=\"1\">{START}{}</measure>", parts.concat())).as_bytes()).unwrap();
    let pins = |i: &Import| -> Vec<(Frac, Frac)> {
        let all = i.score.parts[0].staves[0].measures[0].directions.iter();
        all.filter_map(|d| match d.kind { DirectionKind::Hairpin { len, .. } => Some((d.at, len)), _ => None }).collect()
    };
    // The same one for each of two voices.
    let one = [wedge("crescendo"), note("C", 8, "whole", ""), wedge("stop")];
    let other = [back.into(), wedge("crescendo"), second(note("E", 8, "whole", "")), wedge("stop")];
    let i = read(&[&one[..], &other[..]].concat());
    assert_eq!((pins(&i), i.lost.len()), (vec![(Frac::ZERO, Frac::ONE)], 0));
    // Two at once without numbers.
    let i = read(&[
        wedge("crescendo"), note("C", 4, "half", ""), wedge("diminuendo"), note("D", 2, "quarter", ""), wedge("stop"),
        note("E", 2, "quarter", ""), wedge("stop"),
    ]);
    assert_eq!(pins(&i), [(Frac::ZERO, Frac::new(1, 2)), (Frac::new(1, 2), Frac::new(1, 4))]);
    assert_eq!(i.lost, ["overlapping hairpins, shortened (1)"]);
}

#[test]
fn time_signatures_survive_as_they_are_written() {
    for t in [TimeSig::new(4, 4).symbol(), TimeSig::new(2, 2).symbol(), TimeSig::new(7, 8).grouped("3+2+2".parse().unwrap(), true), Some(TimeSig::new(4, 4))] {
        let s = Score::new("", vec![instrument("violin").unwrap()], 1, t.unwrap(), Key::new(0));
        let i = back(&s);
        assert_eq!((i.score.measures[0].time, i.lost), (t.unwrap(), vec![]));
    }
}

#[test]
fn slurs_between_staves_and_voices_survive_the_trip() {
    let mut doc = Document::new(Score::new("", vec![instrument("piano").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let on = |staff, voice, measure, q| Loc { staff: StaffId { part: 0, staff }, measure, voice, at: Frac::new(q, 4) };
    let spots = [on(0, 0, 0, 0), on(1, 0, 0, 2), on(0, 1, 1, 0), on(1, 0, 1, 3), on(0, 0, 1, 3)];
    for l in spots {
        doc.edit(|t| t.enter(l, Dur::new(Base::Quarter), &[Pitch::new(Step::C, 0, 5 - l.staff.staff as i8 * 2 - l.voice as i8)]));
    }
    let slurs = [(spots[0], spots[1]), (spots[0], spots[2]), (spots[2], spots[4]), (spots[1], spots[4])];
    for (a, b) in slurs {
        assert!(doc.edit(|t| t.toggle_leap(a, b)));
    }
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    let sorted = |s: &Score| {
        let mut all = s.leaps(0);
        all.sort_by_key(|(a, b)| (a.measure, a.at, a.staff, a.voice, b.measure, b.at, b.staff, b.voice));
        all
    };
    assert_eq!(sorted(&i.score), sorted(doc.score()));
    assert_eq!(sorted(doc.score()).len(), 4);
}

#[test]
fn only_accidentals_that_are_not_needed_are_reminders() {
    let sharp = "<note><pitch><step>F</step><alter>1</alter><octave>5</octave></pitch><duration>2</duration><voice>1</voice><type>quarter</type><accidental>sharp</accidental></note>";
    let more = [note("F", 2, "quarter", "<accidental>natural</accidental>"), note("G", 2, "quarter", "<accidental>natural</accidental>"), note("A", 2, "quarter", "<accidental parentheses=\"yes\">natural</accidental>")];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{sharp}{}</measure>", more.concat())).as_bytes()).unwrap();
    let kinds = |s: &Score| s.voice(StaffId { part: 0, staff: 0 }, 0, 0).iter().map(|e| e.notes[0].reminder).collect::<Vec<_>>();
    assert_eq!(kinds(&i.score), [Reminder::None, Reminder::None, Reminder::Shown, Reminder::Bracketed]);
    assert_eq!(kinds(&back(&i.score).score), kinds(&i.score));
}

#[test]
fn a_pickup_measure_keeps_its_length() {
    let first = format!("<measure number=\"0\" implicit=\"yes\">{START}{}</measure>", note("G", 2, "quarter", ""));
    let second = format!("<measure number=\"1\">{}</measure>", note("C", 8, "whole", ""));
    let s = from_musicxml(doc(&(first + &second)).as_bytes()).unwrap().score;
    assert_eq!(s.measures[0].actual, Some(Frac::new(1, 4)));
    assert_eq!(s.measures[1].actual, None);
}

#[test]
fn gaps_and_missing_note_types_are_filled_in() {
    // An eighth's gap, then five eighths with no written value.
    let gap = "<forward><duration>1</duration></forward>";
    let long = "<note><pitch><step>C</step><octave>5</octave></pitch><duration>5</duration><voice>1</voice></note>";
    let s = from_musicxml(doc(&format!("<measure number=\"1\">{START}{gap}{long}{}</measure>", note("D", 2, "quarter", ""))).as_bytes()).unwrap().score;
    let v = &s.parts[0].staves[0].measures[0].voices[0];
    assert!(v[0].is_rest());
    let c: Vec<_> = v.iter().filter(|e| e.notes.iter().any(|n| n.pitch.step == Step::C)).collect();
    assert_eq!(c.iter().map(|e| e.dur.len()).sum::<Frac>(), Frac::new(5, 8));
    assert!(c[..c.len() - 1].iter().all(|e| e.notes[0].tie) && !c[c.len() - 1].notes[0].tie);
}

#[test]
fn other_files_are_refused_politely() {
    for bytes in [&b"hello"[..], b"<html/>", b"PK\x03\x04junk", b"", b"<score-partwise/>"] {
        assert!(from_musicxml(bytes).is_err());
    }
}

#[test]
fn odd_tuplets_can_be_saved_and_opened_again() {
    // Seventeen sixteenths in the time of sixteen.
    let tuplet = "<time-modification><actual-notes>17</actual-notes><normal-notes>16</normal-notes></time-modification>";
    let start = START.replace("<divisions>2<", "<divisions>17<");
    let notes = note("C", 4, "16th", tuplet).repeat(17);
    let s = from_musicxml(doc(&format!("<measure number=\"1\">{start}{notes}</measure>")).as_bytes()).unwrap().score;
    assert_eq!(s.parts[0].staves[0].measures[0].voices[0].len(), 17);
    assert_eq!(from_json(&to_json(&s)).unwrap(), s);
}

#[test]
fn a_score_in_an_ordinary_zip_opens() {
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let plain = zip::write::SimpleFileOptions::default();
    for (name, text) in [("__MACOSX/._a.musicxml", "junk".to_string()), ("a.musicxml", to_musicxml(&demo()))] {
        zip.start_file(name, plain).unwrap();
        std::io::Write::write_all(&mut zip, text.as_bytes()).unwrap();
    }
    let i = from_musicxml(&zip.finish().unwrap().into_inner()).expect("opens");
    assert_eq!(i.score.header, demo().header);
}

#[test]
fn repeats_endings_and_jumps_survive_the_trip() {
    let mut s = Score::new("", vec![instrument("flute").unwrap(), instrument("harp").unwrap()], 9, TimeSig::new(3, 4), Key::new(0));
    let m = &mut s.measures;
    m[0].segno = true;
    (m[1].repeat_start, m[1].ending) = (true, vec![]);
    (m[2].ending, m[3].ending, m[3].repeat_end) = (vec![1, 2], vec![1, 2], Some(3));
    (m[4].ending, m[4].to_coda, m[4].barline) = (vec![3], true, Barline::Double);
    m[5].jump = Some(Jump { to: Target::Segno, until: Until::Coda });
    (m[0].fermata, m[3].fermata) = (Some(Articulation::Fermata), Some(Articulation::LongFermata));
    (m[6].coda, m[6].repeat_start) = (true, true);
    m[7].fine = true;
    m[8].repeat_end = Some(2);
    let i = back(&s);
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.measures, s.measures);
    assert!(i.score.parts.iter().flat_map(|p| &p.staves).flat_map(|s| &s.measures).all(|m| m.directions.is_empty()));
}

/// Four measures with something added to each, and what was understood of them.
fn signs(extra: [&str; 4]) -> Import {
    let full = note("C", 8, "whole", "");
    let measures: String = extra
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let start = if i == 0 { START } else { "" };
            // What comes after `@` goes after the note.
            let (before, after) = e.split_once('@').unwrap_or((e, ""));
            format!("<measure number=\"{}\">{start}{before}{full}{after}</measure>", i + 1)
        })
        .collect();
    from_musicxml(doc(&measures).as_bytes()).unwrap()
}
fn says(words: &str) -> String {
    format!("@<direction><direction-type><words>{words}</words></direction-type></direction>")
}

#[test]
fn jumps_are_understood_from_words_alone() {
    let order = |i: &Import| i.score.playing_order();
    let i = signs(["", &says("Fine"), "", &says("D.C.\n al Fine")]);
    assert_eq!((order(&i), i.lost.len()), (vec![0, 1, 2, 3, 0, 1], 0));
    let i = signs(["", &says("Fine"), "", &says("Menuetto da Capo")]);
    assert_eq!((order(&i), i.lost.len()), (vec![0, 1, 2, 3, 0, 1], 0));
    // Written early, to fit in before the last repeat sign.
    let end = "@<barline location=\"right\"><repeat direction=\"backward\"/></barline>";
    let i = signs([&says("Fine"), "", &says("D.C. al Fine"), end]);
    assert_eq!(order(&i), [0, 1, 2, 3, 0, 1, 2, 3, 0]);
    let i = signs(["", &says("gli DC"), "", ""]);
    assert_eq!(order(&i), [0, 1, 2, 3]);
    let kept: usize = i.score.parts[0].staves[0].measures.iter().map(|m| m.directions.len()).sum();
    assert_eq!(kept, 1, "words about something else are kept");
}

#[test]
fn a_minuet_is_played_again_after_its_trio() {
    let order = |i: &Import| i.score.playing_order();
    let words = |w: &str| says(w).trim_start_matches('@').to_string();
    let bar = "<barline location=\"right\"><repeat direction=\"backward\"/></barline>";
    // At its heading, or where the key changes after a repeat.
    let i = signs(["", "", &words("Trio."), &says("Men. D.C.")]);
    assert_eq!((order(&i), &i.lost[..]), (vec![0, 1, 2, 3, 0, 1], &[][..]));
    let key = "<attributes><key><fifths>-2</fifths></key></attributes>";
    let i = signs(["", &format!("@{bar}"), key, &says("M.D.C.")]);
    assert_eq!((order(&i), &i.lost[..]), (vec![0, 1, 0, 1, 2, 3, 0, 1], &[][..]));
    // On to a coda.
    let i = signs(["", &words("Trio"), &says("Menuetto da capo senza replica"), &words("Coda")]);
    assert_eq!((order(&i), i.score.measures[2].jump.map(|j| j.until)), (vec![0, 1, 2, 0, 3], Some(Until::Coda)));
    // Nobody can tell.
    let i = signs(["", key, "", &says("Menuetto D.C.")]);
    assert!(i.lost.len() == 2 && i.score.measures.iter().all(|m| !m.fine), "{:?}", i.lost);
}

#[test]
fn coda_signs_are_told_apart() {
    let coda = "<direction><direction-type><coda/></direction-type></direction>";
    let segno = "<direction><direction-type><segno/></direction-type></direction>";
    let i = signs([segno, &format!("@{coda}"), "@<sound dalsegno=\"x\"/>", coda]);
    assert_eq!(i.score.playing_order(), [0, 1, 2, 0, 1, 3]);
    // The same, with the first sign written at the next barline.
    let i = signs([segno, coda, "@<sound dalsegno=\"x\"/>", coda]);
    assert_eq!(i.score.playing_order(), [0, 1, 2, 0, 3]);
}

#[test]
fn endings_need_not_be_tidy() {
    let bar = |place: &str, what: &str| format!("<barline location=\"{place}\">{what}</barline>");
    let first = bar("left", "<ending number=\"1\" type=\"start\"/>")
        + "@"
        + &bar("right", "<ending number=\"\" type=\"stop\"/><repeat direction=\"backward\"/>");
    let second = bar("left", "<ending number=\"2\" type=\"start\"/>");
    let i = signs(["", &first, &second, ""]);
    assert_eq!(i.score.playing_order(), [0, 1, 0, 2, 3]);
    assert_eq!(i.lost, Vec::<String>::new());
    let unopened = first.split_once('@').unwrap().1;
    let i = signs(["", &format!("@{unopened}"), &second, ""]);
    assert_eq!(i.score.playing_order(), [0, 1, 0, 2, 3]);
    assert_eq!(i.lost.len(), 1);
}

#[test]
fn grace_notes_survive() {
    let mut doc = Document::new(Score::new("", vec![instrument("harp").unwrap(), instrument("clarinet-bb").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)));
    let grace = |dur: &str, pitches: &[&str]| Grace::new(dur.parse().unwrap(), pitches.iter().map(|p| p.parse().unwrap()));
    doc.edit(|t| {
        for (staff, voice) in [(0, 0), (0, 1), (1, 0)] {
            for (part, measure) in [(0, 0), (0, 2), (1, 0)] {
                if part == 1 && (staff, voice) != (0, 0) {
                    continue;
                }
                for quarters in [0, 1, 3] {
                    let loc = Loc { staff: StaffId { part, staff }, measure, voice, at: Frac::new(quarters, 4) };
                    t.enter(loc, "1/4".parse().unwrap(), &["C5".parse().unwrap(), "G4".parse().unwrap()]);
                    let slur = quarters != 1;
                    t.set_graces(loc, false, |g| *g = Graces { notes: vec![grace("1/8", &["B4"])], slash: slur, slur });
                    // In the middle of a measure, right before a rest or another grace, and at the end.
                    let notes = vec![grace("1/16", &["F#4", "A4"]), grace("1/32.", &["Bb4"])];
                    t.set_graces(loc, true, |g| *g = Graces { notes, slash: false, slur });
                }
            }
        }
        let at = |quarters| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(quarters, 4) };
        t.toggle_slur(at(0), at(3));
    });
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(&i.score, doc.score());
}

#[test]
fn grace_notes_are_given_to_the_note_they_belong_to() {
    let grace = |step: &str, attributes: &str, more: &str| {
        format!("<note><grace {attributes}/><pitch><step>{step}</step><octave>5</octave></pitch><voice>1</voice><type>16th</type>{more}</note>")
    };
    let slur = |kind: &str| format!("<notations><slur type=\"{kind}\"/></notations>");
    let rest = "<note><rest/><duration>2</duration><voice>1</voice></note>";
    let read = |inner: &str| from_musicxml(doc(&format!("<measure number=\"1\">{START}{inner}</measure>")).as_bytes()).unwrap();
    let shape = |i: &Import| -> Vec<(usize, usize)> {
        let v = &i.score.parts[0].staves[0].measures[0].voices[0];
        v.iter().map(|e| (e.before.notes.len(), e.after.notes.len())).collect()
    };
    // Usually to the next, and at the end of a measure to the last.
    let half = |s: &str, more: &str| note(s, 4, "half", more);
    let i = read(&format!("{}{}{}{}", grace("D", "slash=\"yes\"", ""), half("C", ""), half("D", ""), grace("E", "", "")));
    assert_eq!((shape(&i), i.lost.len()), (vec![(1, 0), (0, 1)], 0));
    let first = &i.score.parts[0].staves[0].measures[0].voices[0][0];
    assert!(first.before.slash && first.before.notes[0].dur.to_string() == "1/16");
    // Slurred from the note before, they go with that one instead.
    let i = read(&format!("{}{}{}{}", half("C", &slur("start")), grace("D", "", ""), grace("E", "", &slur("stop")), half("D", "")));
    assert_eq!((shape(&i), i.lost.len()), (vec![(0, 2), (0, 0)], 0));
    assert!(i.score.parts[0].staves[0].measures[0].voices[0][0].after.slur);
    // Before a rest, there is only the note before; and between rests there is none.
    let i = read(&format!("{}{}{rest}{rest}", half("C", ""), grace("D", "", "")));
    assert_eq!((shape(&i)[0], i.lost.len()), ((0, 1), 0));
    let i = read(&format!("{rest}{}{rest}{}", grace("D", "", ""), half("C", "")));
    assert_eq!(i.lost.len(), 1);
}

#[test]
fn a_phrase_from_a_grace_note_is_kept() {
    let slur = |kind: &str| format!("<notations><slur type=\"{kind}\"/></notations>");
    let grace = format!("<note><grace/><pitch><step>D</step><octave>5</octave></pitch><voice>1</voice><type>eighth</type>{}</note>", slur("start"));
    let inner = format!("{grace}{}{}", note("C", 4, "half", ""), note("D", 4, "half", &slur("stop")));
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{inner}</measure>")).as_bytes()).unwrap();
    let v = &i.score.parts[0].staves[0].measures[0].voices[0];
    assert!(v[0].before.slur && v[0].slur_start && v[1].slur_end);
    assert_eq!(i.lost, Vec::<String>::new());
}

/// A note of a tuplet, with the length the file counts for it.
fn counted(step: &str, voice: u8, units: u32, kind: &str, tuplet: (u8, u8)) -> String {
    format!(
        "<note><pitch><step>{step}</step><octave>5</octave></pitch><duration>{units}</duration><voice>{voice}</voice><type>{kind}</type>\
         <time-modification><actual-notes>{}</actual-notes><normal-notes>{}</normal-notes></time-modification></note>",
        tuplet.0, tuplet.1
    )
}

fn onsets(i: &Import, voice: usize) -> Vec<String> {
    let v = &i.score.parts[0].staves[0].measures[0].voices[voice];
    with_onsets(v).filter(|(_, e)| !e.is_rest()).map(|(at, _)| at.to_string()).collect()
}

#[test]
fn tuplets_with_rounded_lengths_are_read_exactly() {
    let start = START.replace("<divisions>2<", "<divisions>1024<");
    let triplet = |voice, units: [u32; 3]| units.map(|u| counted("C", voice, u, "eighth", (3, 2))).concat();
    let quarter = |voice: u8| note("D", 1024, "quarter", "").replace("<voice>1<", &format!("<voice>{voice}<"));
    let move_by = |way: &str, units: u32| format!("<{way}><duration>{units}</duration></{way}>");
    let hairpin = |kind: &str| format!("<direction><direction-type><wedge type=\"{kind}\"/></direction-type><offset>341</offset></direction>");
    let inner = [
        // The last does not make up for the others, so the count runs behind from here on.
        triplet(1, [341, 341, 341]),
        quarter(1),
        hairpin("crescendo"),
        triplet(1, [341, 342, 341]),
        [205, 205, 204, 205, 205].map(|u| counted("E", 1, u, "16th", (5, 4))).concat(),
        hairpin("stop"),
        // The second voice begins after a triplet's rest that is only a move forward.
        move_by("backup", 4095),
        move_by("forward", 341),
        counted("A", 2, 341, "eighth", (3, 2)),
        counted("A", 2, 341, "eighth", (3, 2)),
        quarter(2),
    ]
    .concat();
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{start}{inner}</measure>")).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let first = ["0/1", "1/12", "1/6", "1/4", "1/2", "7/12", "2/3", "3/4", "4/5", "17/20", "9/10", "19/20"];
    assert_eq!(onsets(&i, 0), first);
    assert_eq!(onsets(&i, 1), ["1/12", "1/6", "1/4"]);
    assert_eq!(i.score.measures[0].actual, None);
    // What was read can also be saved.
    assert!(from_json(&to_json(&i.score)).unwrap() == i.score);
}

#[test]
fn a_length_the_file_could_have_stated_is_believed() {
    // Two eighths swung by the file, and a whole rest that only means the measure.
    let start = START.replace("<divisions>2<", "<divisions>24<");
    let swung = [note("C", 16, "eighth", ""), note("D", 8, "eighth", ""), note("E", 72, "half", "<dot/>")].concat();
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{start}{swung}</measure>")).as_bytes()).unwrap();
    assert_eq!(onsets(&i, 0), ["0/1", "1/6", "1/4"]);
}

/// A part with these instruments, clef and notes.
fn drums(name: &str, sounds: &[(&str, &str, u8)], attributes: &str, notes: &str) -> Import {
    let list: String = sounds.iter().map(|(id, n, _)| format!("<score-instrument id=\"{id}\"><instrument-name>{n}</instrument-name></score-instrument>")).collect();
    let keys: String = sounds
        .iter()
        .map(|(id, _, k)| format!("<midi-instrument id=\"{id}\"><midi-channel>10</midi-channel><midi-unpitched>{k}</midi-unpitched></midi-instrument>"))
        .collect();
    let xml = format!(
        "<score-partwise version=\"4.0\"><part-list><score-part id=\"P1\"><part-name>{name}</part-name>{list}{keys}</score-part></part-list>\
         <part id=\"P1\"><measure number=\"1\"><attributes><divisions>1</divisions><time><beats>4</beats><beat-type>4</beat-type></time>{attributes}</attributes>\
         {notes}</measure></part></score-partwise>"
    );
    from_musicxml(xml.as_bytes()).unwrap()
}
fn hit(place: &str, id: &str, more: &str) -> String {
    let (step, octave) = place.split_at(1);
    let which = if id.is_empty() { String::new() } else { format!("<instrument id=\"{id}\"/>") };
    format!(
        "<note><unpitched><display-step>{step}</display-step><display-octave>{octave}</display-octave></unpitched><duration>1</duration>{which}\
         <voice>1</voice><type>quarter</type>{more}</note>"
    )
}
const PERCUSSION: &str = "<clef><sign>percussion</sign></clef>";
/// The key and shape of each note.
fn struck(i: &Import) -> Vec<(u8, Head, String)> {
    let p = &i.score.parts[0];
    let of = |n: &Note| p.instrument.drum(n.pitch).map(|d| (d.key, d.head, d.at.to_string())).unwrap();
    p.staves[0].measures[0].voices[0].iter().flat_map(|e| &e.notes).map(of).collect()
}

#[test]
fn drums_from_other_programs_are_told_apart() {
    let notes = hit("F4", "K", "") + &hit("G5", "H", "<notehead>x</notehead>") + &hit("G5", "O", "<notehead>circle-x</notehead>") + &hit("C5", "S", "");
    let i = drums("Drumset", &[("K", "Kick", 37), ("H", "Hi-Hat", 43), ("O", "Open", 47), ("S", "Snare", 39)], PERCUSSION, &notes);
    assert_eq!(i.lost, Vec::<String>::new());
    let p = &i.score.parts[0].instrument;
    assert_eq!((&p.id[..], p.lines, p.program), ("drum-set", 5, 0));
    let s = struck(&i);
    assert_eq!(s.iter().map(|s| s.0).collect::<Vec<_>>(), [36, 42, 46, 38]);
    assert_eq!(s.iter().map(|s| s.1).collect::<Vec<_>>(), [Head::Normal, Head::X, Head::CircleX, Head::Normal]);
    assert_eq!(s[1].2[..1], s[2].2[..1]);
    assert_ne!(s[1].2, s[2].2);
    // The rest of the kit can still be written.
    assert!(p.kit.iter().any(|d| d.name == "Crash cymbal"));
    assert_eq!(back(&i.score).score, i.score);
}

#[test]
fn one_line_staves_are_read_whichever_line_they_mean() {
    let one = "<staff-details><staff-lines>1</staff-lines></staff-details>";
    for place in ["E4", "B4"] {
        let i = drums("Triangle", &[("T", "Triangle", 82)], &format!("{PERCUSSION}{one}"), &hit(place, "T", "").repeat(4));
        assert_eq!(i.lost, Vec::<String>::new());
        assert_eq!(i.score.parts[0].instrument.lines, 1);
        assert_eq!(struck(&i), vec![(81, Head::Normal, "B4".to_string()); 4]);
        assert_eq!(back(&i.score).score, i.score);
    }
}

#[test]
fn sounds_a_file_leaves_out_are_guessed_and_what_is_odd_is_reported() {
    // No instruments named at all, in a part known by its name.
    let i = drums("Bass Drum", &[], PERCUSSION, &hit("A4", "", "").repeat(4));
    assert_eq!((struck(&i)[0].0, i.lost.len()), (36, 0));
    let i = drums("Brake drum", &[], PERCUSSION, &hit("A4", "", "").repeat(4));
    assert_eq!(i.lost.len(), 1, "{:?}", i.lost);
    let i = drums("Cowbell", &[], PERCUSSION, &(hit("A4", "", "<notehead>arrow up</notehead>") + &note("C", 1, "quarter", "") + &hit("A4", "", "").repeat(2)));
    assert_eq!(i.lost.len(), 2, "{:?}", i.lost);
    assert_eq!(struck(&i).iter().map(|s| s.0).collect::<Vec<_>>(), [56; 4]);
}

#[test]
fn ornaments_and_playing_marks_survive() {
    let mut doc = Document::new(Score::new("", ["clarinet-bb", "harp", "snare-drum", "violin"].map(|i| instrument(i).unwrap()).to_vec(), 4, TimeSig::new(4, 4), Key::new(-2)));
    let l = |part, measure, n, d| Loc { staff: StaffId { part, staff: 0 }, measure, voice: 0, at: Frac::new(n, d) };
    let p = |s: &str| -> Pitch { s.parse().unwrap() };
    doc.edit(|t| {
        for (i, kind) in OrnamentKind::ALL.into_iter().enumerate() {
            let at = l(0, 0, i as i64, 8);
            t.enter(at, "1/8".parse().unwrap(), &[p("Bb4"), p("D5")]);
            t.set_ornament(at, Some(Ornament { kind, above: Some(-1), below: Some(1), line: false }));
        }
        // A line over a barline, and one within its note.
        t.enter(l(0, 1, 1, 2), "1/1".parse().unwrap(), &[p("Eb5")]);
        t.set_ornament(l(0, 1, 1, 2), Some(Ornament { above: Some(0), line: true, ..Ornament::new(OrnamentKind::Trill) }));
        t.enter(l(0, 2, 1, 2), "1/2".parse().unwrap(), &[p("G5")]);
        t.set_ornament(l(0, 2, 1, 2), Some(Ornament { line: true, ..Ornament::new(OrnamentKind::Trill) }));
        for (i, a) in [Articulation::UpBow, Articulation::DownBow, Articulation::Harmonic, Articulation::Breath].into_iter().enumerate() {
            t.enter(l(0, 3, i as i64, 4), "1/4".parse().unwrap(), &[p("F4")]);
            t.toggle_articulation(l(0, 3, i as i64, 4), a);
        }
        use Articulation::*;
        for (i, a) in [Staccatissimo, Stopped, Open, Snap, ShortFermata, LongFermata, Fermata, Caesura].into_iter().enumerate() {
            let at = l(3, i / 4, i as i64 % 4, 4);
            t.enter(at, "1/4".parse().unwrap(), &[p("F4")]);
            t.toggle_articulation(at, a);
        }
        for (m, a) in [(0, Arpeggio::Up), (1, Arpeggio::Down)] {
            t.enter(l(1, m, 0, 1), "1/1".parse().unwrap(), &[p("C4"), p("Eb4"), p("G4")]);
            t.set_arpeggio(l(1, m, 0, 1), Some(a));
        }
        t.enter(l(1, 2, 0, 1), "1/1".parse().unwrap(), &[p("C5"), p("Eb5")]);
        t.set_gliss(l(1, 1, 0, 1), true);
        t.enter(l(2, 0, 0, 1), "1/1".parse().unwrap(), &[p("B4")]);
        t.set_ornament(l(2, 0, 0, 1), Some(Ornament::new(OrnamentKind::Trill)));
    });
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score, *doc.score());
}

#[test]
fn trills_are_read_as_other_programs_write_them() {
    let on = |inside: &str| format!("<notations><ornaments>{inside}</ornaments></notations>");
    let tie = |kind: &str| format!("<tie type=\"{kind}\"/>");
    let first = [
        // Without a line, with a sign, and then a line over notes that are not tied.
        note("C", 2, "quarter", &on("<trill-mark/><accidental-mark>sharp</accidental-mark>")),
        note("D", 2, "quarter", &on("<trill-mark/><wavy-line type=\"start\"/>")),
        note("E", 2, "quarter", &on("<wavy-line type=\"continue\"/>")),
        note("F", 2, "quarter", &on("<wavy-line type=\"stop\"/>")),
    ];
    let second = [
        note("G", 4, "half", &(tie("start") + &on("<trill-mark/><wavy-line type=\"start\"/>"))),
        note("G", 2, "quarter", &(tie("stop") + &on("<wavy-line type=\"stop\"/>"))),
        note("A", 1, "eighth", &on("<wavy-line type=\"start\"/>")),
        note("B", 1, "eighth", &on("<turn/><mordent/><delayed-turn/><schleifer/>")),
    ];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{}</measure><measure number=\"2\">{}</measure>", first.concat(), second.concat())).as_bytes()).unwrap();
    let got = |m: usize| -> Vec<Option<(OrnamentKind, Option<i8>, bool)>> {
        i.score.parts[0].staves[0].measures[m].voices[0].iter().map(|e| e.ornament.map(|o| (o.kind, o.above, o.line))).collect()
    };
    let trill = |above, line| Some((OrnamentKind::Trill, above, line));
    assert_eq!(got(0), [trill(Some(1), false), trill(None, true), trill(None, true), None]);
    assert_eq!(got(1), [trill(None, true), None, None, Some((OrnamentKind::Turn, None, false))]);
    for lost in ["wavy lines", "second ornaments", "unusual ornaments, shown", "unusual ornaments"] {
        assert!(i.lost.iter().any(|l| l.contains(lost)), "{lost} in {:?}", i.lost);
    }
    assert_eq!(i.lost.len(), 4);
}

#[test]
fn clef_changes_inside_a_measure_survive_the_trip() {
    let mut doc = Document::new(demo());
    let harp = doc.score().parts.iter().position(|p| p.staves.len() == 2).unwrap();
    let ids: Vec<StaffId> = doc.score().staff_ids().filter(|id| !doc.score().parts[id.part].instrument.is_kit()).collect();
    doc.edit(|t| {
        for (n, id) in ids.iter().enumerate() {
            for m in 0..12 {
                // On notes, and while others last or nothing sounds.
                for (k, eighths) in [1, 3, 4].into_iter().enumerate() {
                    if (n + m) % (k + 2) == 0 {
                        t.set_clef_from(*id, m, Frac::new(eighths, 8), [Clef::Alto, Clef::Bass, Clef::Treble, Clef::Tenor][(n + m + k) % 4]);
                    }
                }
            }
        }
    });
    let s = doc.score();
    let i = back(s);
    assert_eq!(i.lost, Vec::<String>::new());
    let count = |s: &Score| ids.iter().map(|id| (0..12).map(|m| s.clef_changes(*id, m).len()).sum::<usize>()).sum::<usize>();
    assert!(count(s) > 100);
    for id in ids {
        for m in 0..12 {
            assert_eq!(i.score.clef_at(id, m), s.clef_at(id, m), "{id:?} measure {}", m + 1);
            assert_eq!(i.score.clef_changes(id, m), s.clef_changes(id, m), "{id:?} measure {}", m + 1);
            assert_eq!(i.score.staff_measure(id, m).voices, s.staff_measure(id, m).voices);
        }
    }
    assert_eq!(i.score.parts[harp].staves.len(), 2);
}

#[test]
fn a_clef_at_the_end_of_a_measure_belongs_to_the_next() {
    let clef = |sign: &str, line| format!("<attributes><clef><sign>{sign}</sign><line>{line}</line></clef></attributes>");
    let half = note("C", 4, "half", "");
    let text = doc(&format!(
        "<measure number=\"1\">{START}{half}{}{half}{}</measure><measure number=\"2\">{half}{half}</measure>",
        clef("F", 4),
        clef("C", 4)
    ));
    let i = from_musicxml(text.as_bytes()).unwrap();
    let id = StaffId { part: 0, staff: 0 };
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.clef_changes(id, 0), [ClefChange { at: Frac::new(1, 2), clef: Clef::Bass }]);
    assert_eq!(i.score.staff_measure(id, 1).clef, Some(Clef::Tenor));
}

#[test]
fn tuplets_of_any_ratio_survive_the_trip() {
    for (time, dur) in [((4, 4), "1/16:6/4"), ((4, 4), "1/8:7/4"), ((6, 8), "1/8:2/3"), ((6, 8), "1/16:5/6"), ((4, 4), "1/32:11/8")] {
        let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 1, TimeSig::new(time.0, time.1), Key::new(0)));
        let dur: Dur = dur.parse().unwrap();
        let mut loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
        for _ in 0..dur.tuplet.unwrap().actual {
            loc = doc.edit(|t| t.enter(loc, dur, &[Pitch::new(Step::C, 0, 5)])).unwrap();
        }
        let xml = to_musicxml(doc.score());
        assert_eq!((xml.matches("<tuplet type=\"start\"").count(), xml.matches("<tuplet type=\"stop\"").count()), (1, 1), "{dur}");
        let i = back(doc.score());
        assert_eq!(i.lost, Vec::<String>::new());
        assert_eq!(i.score.parts[0].staves, doc.score().parts[0].staves, "{dur}");
    }
}

#[test]
fn notes_stacked_on_another_take_its_voice_and_length() {
    let low = "<note><chord/><pitch><step>C</step><octave>4</octave></pitch><duration>1</duration><type>eighth</type></note>";
    let first = note("E", 2, "quarter", "").replace("<voice>1</voice>", "<voice>3</voice>");
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{first}{low}{}</measure>", note("G", 6, "half", "<dot/>"))).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let voices = &i.score.parts[0].staves[0].measures[0].voices;
    let chord = voices.iter().flatten().find(|e| e.notes.len() == 2).expect("one chord");
    assert_eq!(chord.dur, Dur::new(Base::Quarter));
}

#[test]
fn the_shortest_notes_survive_the_trip() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 1, TimeSig::new(2, 4), Key::new(0)));
    let mut loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
    for base in [Base::N128, Base::N128, Base::N256, Base::N256, Base::N128, Base::N64] {
        loc = doc.edit(|t| t.enter(loc, Dur::new(base), &[Pitch::new(Step::C, 0, 5)])).unwrap();
    }
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.parts[0].staves, doc.score().parts[0].staves);
}

#[test]
fn lyrics_survive_the_trip() {
    let mut doc = Document::new(Score::new("", vec![instrument("alto").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let mut loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
    let words = [("Ky", Follow::Hyphen), ("ri", Follow::Hyphen), ("e‿e", Follow::Space), ("<lé>", Follow::Line)];
    for (i, (text, follow)) in words.into_iter().enumerate() {
        let here = loc;
        loc = doc.edit(|t| t.enter(here, Dur::new(Base::Quarter), &[Pitch::new(Step::C, 0, 5)])).unwrap();
        doc.edit(|t| {
            t.set_syllable(here, 0, Some((text, follow)));
            t.set_syllable(here, 2, (i != 1).then_some(("la", Follow::Space)));
        });
    }
    let xml = to_musicxml(doc.score());
    let kinds: Vec<&str> = xml.lines().filter_map(|l| l.trim().strip_prefix("<syllabic>")?.split('<').next()).collect();
    assert_eq!(kinds, ["begin", "single", "middle", "end", "single", "single", "single"]);
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.parts[0].staves, doc.score().parts[0].staves);
}

#[test]
fn hyphens_typed_as_text_become_real_ones() {
    let sung = |t: &str| format!("<lyric><syllabic>single</syllabic><text>{t}</text></lyric>");
    let notes = note("C", 2, "quarter", &sung("glo-")) + &note("D", 2, "quarter", &sung("ri__")) + &note("E", 4, "half", &sung("-"));
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{notes}</measure>")).as_bytes()).unwrap();
    let words = i.score.voice(StaffId { part: 0, staff: 0 }, 0, 0).iter().flat_map(|e| &e.lyrics).map(|s| (s.text.as_str(), s.follow));
    assert_eq!(words.collect::<Vec<_>>(), [("glo", Follow::Hyphen), ("ri", Follow::Line), ("-", Follow::Space)]);
}

#[test]
fn every_instrument_is_known_again_by_its_name_and_sound() {
    for i in catalog() {
        let s = Score::new("", vec![i.clone()], 1, TimeSig::new(4, 4), Key::new(0));
        let back = from_musicxml(to_musicxml(&s).as_bytes()).unwrap().score.parts.remove(0).instrument;
        assert_eq!((back.id, back.name, back.clefs, back.transposition), (i.id, i.name, i.clefs, i.transposition));
    }
}

#[test]
fn changes_of_instrument_survive() {
    let get = |id: &str| instrument(id).unwrap();
    let mut doc = Document::new(Score::new("Doubling", vec![get("flute"), get("clarinet-bb"), get("violin")], 9, TimeSig::new(4, 4), Key::new(2)));
    for part in 0..3 {
        for m in [0, 3, 4, 6, 7, 8] {
            let loc = Loc { staff: StaffId { part, staff: 0 }, measure: m, voice: 0, at: Frac::ZERO };
            doc.edit(|t| t.enter(loc, Dur::new(Base::Half), &[Pitch::new(Step::A, 0, 4)]));
        }
    }
    let first: Vec<Instrument> = doc.score().parts.iter().map(|p| p.instrument.clone()).collect();
    doc.edit(|t| {
        t.set_instrument(0, 3, get("piccolo"));
        t.set_instrument(0, 6, first[0].clone());
        t.set_instrument(1, 3, get("bass-clarinet"));
        t.set_instrument(1, 4, get("clarinet-a"));
        t.set_instrument(1, 7, first[1].clone());
        t.set_instrument(2, 7, get("viola"));
        t.set_clef(StaffId { part: 2, staff: 0 }, 8, Some(Clef::Treble));
    });
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    for (a, b) in i.score.parts.iter().zip(&doc.score().parts) {
        assert_eq!(a, b);
    }
    // Each is written in its own key.
    let x = to_musicxml(doc.score());
    let clarinet = x.split("<part id=\"P2\">").nth(1).unwrap().split("</part>").next().unwrap();
    let fifths: Vec<&str> = clarinet.split("<fifths>").skip(1).map(|t| t.split('<').next().unwrap()).collect();
    assert_eq!(fifths, ["4", "-1", "4"]);
    assert!(x.contains("<instrument-change id=\"P1-2-I1\"/>") && x.contains("<words>Piccolo</words>"));
}

#[test]
fn a_changed_transposition_is_a_change_of_instrument() {
    let att = |s: &str| format!("<attributes>{s}</attributes>");
    let t = |d: i32, c: i32| format!("<transpose><diatonic>{d}</diatonic><chromatic>{c}</chromatic></transpose>");
    let bar = |n: u32, before: &str| format!("<measure number=\"{n}\">{before}{}</measure>", note("C", 8, "whole", ""));
    let start = START.replace("</attributes>", &format!("{}</attributes>", t(-1, -2)));
    let text = doc(&(bar(1, &start) + &bar(2, &att(&t(-2, -3))) + &bar(3, "") + &bar(4, &att(&t(-1, -2)))));
    let i = from_musicxml(text.as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let p = &i.score.parts[0];
    assert_eq!(p.changes.iter().map(|c| c.measure).collect::<Vec<_>>(), [1, 3]);
    let sounds: Vec<String> = (0..4).map(|m| p.staves[0].measures[m].voices[0][0].notes[0].pitch.to_string()).collect();
    assert_eq!(sounds, ["Bb4", "A4", "A4", "Bb4"]);
}

#[test]
fn four_voices_survive_the_trip() {
    let mut doc = Document::new(Score::new("", vec![instrument("piano").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    for staff in 0..2 {
        for (voice, step) in [Step::G, Step::E, Step::C, Step::A].into_iter().enumerate() {
            for measure in 0..2 {
                // Each with its own rhythm, slurred.
                let loc = |n| Loc { staff: StaffId { part: 0, staff }, measure, voice, at: Frac::new(n, 8) };
                let dur = Dur::new([Base::Half, Base::Quarter, Base::Eighth, Base::Half][voice]);
                doc.edit(|t| {
                    t.enter(loc(0), dur, &[Pitch::new(step, 0, 4)]);
                    t.enter(loc(4), dur, &[Pitch::new(step, 0, 4)]);
                    t.toggle_slur(loc(0), loc(4));
                });
            }
        }
    }
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.parts, doc.score().parts);
}

#[test]
fn voices_go_where_the_file_has_their_stems() {
    let rest = "<backup><duration>4</duration></backup>";
    let n = |step: &str, voice: u8, stem: &str| {
        note(step, 4, "half", "").replace("<voice>1</voice>", &format!("<voice>{voice}</voice>")).replace("</type>", &format!("</type><stem>{stem}</stem>"))
    };
    let bar = |k: u8, start: &str, notes: [String; 3]| format!("<measure number=\"{k}\">{start}{}</measure>", notes.join(rest));
    // The second voice is an upper one here, against its number.
    let text = doc(&(bar(1, START, [n("G", 1, "up"), n("E", 2, "up"), n("C", 3, "down")]) + &bar(2, "", [n("G", 1, "up"), n("C", 3, "down"), String::new()])));
    let i = from_musicxml(text.as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let steps = |m: usize| -> Vec<Option<Step>> {
        i.score.parts[0].staves[0].measures[m].voices.iter().map(|v| Some(v.first()?.notes.first()?.pitch.step)).collect()
    };
    assert_eq!(steps(0), [Some(Step::G), None, Some(Step::E), Some(Step::C)]);
    assert_eq!(steps(1), [Some(Step::G), None, None, Some(Step::C)]);
}

#[test]
fn chord_symbols_survive_the_trip() {
    let i = ["clarinet-bb", "piano"].map(|i| instrument(i).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("", i, 2, TimeSig::new(4, 4), Key::new(-3)));
    doc.edit(|t| {
        for (part, chords) in [["C", "F#m7b5/A", "Bbmaj7", "Eb(b5)"], ["G7#9", "Csus4", "D6/9", "Abdim7/Gb"]].into_iter().enumerate() {
            for (n, h) in chords.into_iter().enumerate() {
                // In the middle of a note, too, and in a measure of rest.
                let d = Direction::new(Frac::new(n as i64 % 2 * 3, 4), DirectionKind::Chord(h.parse().unwrap()));
                t.add_direction(StaffId { part, staff: part }, n / 2, d);
            }
            t.enter(Loc { staff: StaffId { part, staff: part }, measure: 0, voice: 0, at: Frac::ZERO }, Dur::new(Base::Whole), &["C4".parse().unwrap()]);
        }
    });
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.parts, doc.score().parts);
    // As the clarinet reads them, with the names of their kinds.
    let x = to_musicxml(doc.score());
    assert!(x.contains("<root><root-step>G</root-step><root-alter>1</root-alter></root><kind text=\"m7b5\">half-diminished</kind><bass><bass-step>B</bass-step></bass>"));
}

#[test]
fn chords_are_named_when_a_file_only_says_their_kind() {
    let harmony = |s: &str| format!("<harmony><root><root-step>C</root-step></root>{s}</harmony>");
    let h = [
        harmony("<kind>minor-seventh</kind>") + &note("C", 2, "quarter", ""),
        harmony("<kind>dominant</kind><degree><degree-value>9</degree-value><degree-alter>-1</degree-alter><degree-type>add</degree-type></degree>") + &note("C", 2, "quarter", ""),
        harmony("<kind text=\"7omit3\">dominant</kind><degree><degree-value>3</degree-value><degree-type>subtract</degree-type></degree>") + &note("C", 2, "quarter", ""),
        harmony("<kind>none</kind>") + &note("C", 2, "quarter", ""),
    ];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{}</measure>", h.concat())).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let got: Vec<String> = i.score.parts[0].staves[0].measures[0].directions.iter().map(|d| match &d.kind {
        DirectionKind::Chord(h) => h.to_string(),
        k => format!("{k:?}"),
    }).collect();
    assert_eq!(got, ["Cm7", "C7b9", "C7omit3", "Technique(\"N.C.\")"]);
}

#[test]
fn a_player_can_go_from_drums_to_bells_and_back() {
    let players = [
        vec!["snare-drum", "glockenspiel", "snare-drum", "xylophone", "glockenspiel"],
        vec!["glockenspiel", "tam-tam", "triangle", "glockenspiel", "tam-tam"],
        vec!["timpani", "cymbals", "timpani", "timpani", "cymbals"],
    ];
    let get = |id: &str| instrument(id).unwrap();
    let mut doc = Document::new(Score::new("", players.iter().map(|p| get(p[0])).collect(), 11, TimeSig::new(4, 4), Key::new(2)));
    doc.edit(|t| {
        for (part, p) in players.iter().enumerate() {
            for (i, id) in p.iter().enumerate().skip(1) {
                t.set_instrument(part, i * 2, get(id));
            }
            for (i, id) in p.iter().enumerate() {
                let pitch = get(id).kit.first().map_or("F4".parse().unwrap(), |d| d.at);
                // The second measure of each two has nothing in it.
                t.enter(Loc { staff: StaffId { part, staff: 0 }, measure: i * 2, voice: 0, at: Frac::ZERO }, Dur::new(Base::Half), &[pitch]);
            }
        }
    });
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    for (a, b) in i.score.parts.iter().zip(&doc.score().parts) {
        let list = |p: &Part| p.instruments().into_iter().cloned().collect::<Vec<_>>();
        assert_eq!(list(a), list(b));
        assert_eq!(a, b);
    }
}

#[test]
fn drums_and_bells_are_told_apart_without_being_named() {
    // As from a program that says no more than which sound each note is for.
    let sound = |id: &str, name: &str| format!("<score-instrument id=\"{id}\"><instrument-name>{name}</instrument-name></score-instrument>");
    let list = sound("S", "Snare Drum") + &sound("G", "Glockenspiel")
        + "<midi-instrument id=\"S\"><midi-channel>10</midi-channel><midi-unpitched>39</midi-unpitched></midi-instrument>\
           <midi-instrument id=\"G\"><midi-program>10</midi-program></midi-instrument>";
    let clef = |c: &str| format!("<attributes><clef><sign>{c}</sign></clef></attributes>");
    let hit = "<note><unpitched><display-step>C</display-step><display-octave>5</display-octave></unpitched><duration>8</duration><instrument id=\"S\"/><voice>1</voice><type>whole</type></note>";
    let bell = note("E", 8, "whole", "").replace("<voice>", "<instrument id=\"G\"/><voice>");
    let rest = "<note><rest measure=\"yes\"/><duration>8</duration></note>";
    let measures = [
        START.replace("<sign>G</sign><line>2</line>", "<sign>percussion</sign>") + hit,
        rest.to_string(),
        clef("G") + &bell,
        // Said ahead of time, at the end of the line.
        bell.clone() + &clef("percussion"),
        hit.to_string(),
    ];
    let measures: String = measures.iter().enumerate().map(|(i, m)| format!("<measure number=\"{}\">{m}</measure>", i + 1)).collect();
    let x = doc(&measures).replace("<part-name>Flute</part-name>", &format!("<part-name>Percussion 1</part-name>{list}"));
    let i = from_musicxml(x.as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let p = &i.score.parts[0];
    let got: Vec<(usize, &str, bool)> = [(0, &p.instrument)].into_iter().chain(p.changes.iter().map(|c| (c.measure, &c.instrument))).map(|(m, i)| (m, &i.name[..], i.is_kit())).collect();
    assert_eq!(got, [(0, "Percussion 1", true), (2, "Glockenspiel", false), (4, "Percussion 1", true)]);
    assert_eq!(p.changes[0].instrument.id, "glockenspiel");
    let staff = StaffId { part: 0, staff: 0 };
    assert_eq!([0, 2, 4].map(|m| i.score.clef_at(staff, m)), [Clef::Percussion, Clef::Treble, Clef::Percussion]);
}

#[test]
fn changes_of_tempo_survive_the_trip() {
    let i = ["flute", "violin"].map(|i| instrument(i).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("", i, 8, TimeSig::new(3, 4), Key::new(0)));
    let f = Frac::new;
    let gradual = |text: &str, faster, len| Pace::Gradual(Gradual { text: text.into(), faster, len, to: None });
    let mark = |text: &str, quarters| Pace::Mark(Tempo { text: text.into(), quarters });
    let all = [
        (0, f(0, 1), mark("Andante", 72.0)),
        (0, f(1, 4), gradual("poco accel.", true, f(1, 2))),
        (1, f(1, 2), mark("", 90.0)),
        (2, f(1, 8), gradual("rit.", false, f(3, 2))),
        (4, f(0, 1), Pace::Back("a tempo".into())),
        (4, f(0, 1), gradual("string.", true, f(9, 4))),
        (7, f(0, 1), mark("Presto", 168.0)),
        (7, f(2, 4), gradual("rall.", false, f(1, 4))),
    ];
    doc.edit(|t| all.iter().for_each(|(m, at, p)| t.set_info(*m, |i| i.set_pace(*at, p.clone()))));
    let i = back(doc.score());
    assert_eq!(i.lost, Vec::<String>::new());
    assert_eq!(i.score.measures, doc.score().measures);
    assert_eq!(i.score.parts, doc.score().parts);
}

#[test]
fn words_about_the_speed_are_for_everyone_and_last_until_the_next() {
    let words = |w: &str, more: &str| format!("<direction><direction-type><words>{w}</words></direction-type>{more}</direction>");
    let half = |s: &str| note(s, 4, "half", "");
    let measures = [
        START.to_string() + &half("C") + &words("rit.", "<sound tempo=\"60\"/>") + &half("D"),
        half("C") + &words("a tempo", "") + &half("D"),
        half("C") + &words("accel.", "") + &half("D"),
        half("C") + "<direction><sound tempo=\"99\"/></direction>" + &half("D"),
    ];
    let measures: String = measures.iter().enumerate().map(|(i, m)| format!("<measure number=\"{}\">{m}</measure>", i + 1)).collect();
    // Both parts have the words.
    let x = doc(&measures).replace("</part-list>", "<score-part id=\"P2\"><part-name>Oboe</part-name></score-part></part-list>")
        .replace("</score-partwise>", &format!("<part id=\"P2\">{measures}</part></score-partwise>"));
    let i = from_musicxml(x.as_bytes()).unwrap();
    assert_eq!(i.lost, ["tempo changes inside a measure that aren't shown (2)"]);
    let middle = Frac::new(1, 2);
    let gradual = |text: &str, faster, len| Pace::Gradual(Gradual { text: text.into(), faster, len, to: None });
    let got: Vec<Vec<TempoChange>> = i.score.measures.iter().map(MeasureInfo::paces).collect();
    assert_eq!(got[0], [TempoChange { at: middle, kind: gradual("rit.", false, Frac::new(1, 1)) }]);
    assert_eq!(got[1], [TempoChange { at: middle, kind: Pace::Back("a tempo".into()) }]);
    assert_eq!(got[2], [TempoChange { at: middle, kind: gradual("accel.", true, middle) }]);
    assert!(got[3].is_empty());
    assert!(i.score.parts.iter().flat_map(|p| &p.staves[0].measures).all(|m| m.directions.is_empty()));
}

#[test]
fn octave_lines_keep_the_notes_that_sound() {
    let shift = |t: &str| format!("<direction><direction-type><octave-shift {t}/></direction-type></direction>");
    let one = [note("C", 4, "half", ""), shift("type=\"down\" size=\"8\""), note("D", 4, "half", "")];
    let two = [note("E", 4, "half", ""), shift("type=\"stop\" size=\"8\""), shift("type=\"up\" size=\"15\""), note("F", 4, "half", ""), shift("type=\"stop\" size=\"15\"")];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{}</measure><measure number=\"2\">{}</measure>", one.concat(), two.concat())).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let id = StaffId { part: 0, staff: 0 };
    let on = |s: &Score| [(0, 0), (0, 1), (1, 0), (1, 1)].map(|(m, h)| s.octave_on(id, m, Frac::new(h, 2)));
    assert_eq!(on(&i.score), [0, 1, 1, -2]);
    let xml = to_musicxml(&i.score);
    assert_eq!(xml.matches("<octave-shift type=\"down\" size=\"8\"").count(), 1);
    assert_eq!(xml.matches("<octave-shift type=\"up\" size=\"15\"").count(), 1);
    let again = from_musicxml(xml.as_bytes()).unwrap().score;
    assert_eq!(again.parts[0].staves, i.score.parts[0].staves);
}

#[test]
fn pedals_go_down_change_and_come_up() {
    let pedal = |t: &str| format!("<direction><direction-type><pedal type=\"{t}\" line=\"yes\"/></direction-type></direction>");
    let one = [note("C", 4, "half", ""), pedal("start"), note("D", 4, "half", "")];
    let two = [pedal("change"), note("E", 4, "half", ""), pedal("stop"), note("F", 4, "half", "")];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{}</measure><measure number=\"2\">{}</measure>", one.concat(), two.concat())).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let half = Frac::new(1, 2);
    let there = |s: &Score| [0, 1].map(|m| s.parts[0].staves[0].measures[m].directions.clone());
    let press = |at| vec![Direction::new(at, DirectionKind::Pedal { len: half })];
    assert_eq!(there(&i.score), [press(half), press(Frac::ZERO)]);
    assert_eq!(there(&back(&i.score).score), there(&i.score));
}

#[test]
fn hairpins_of_two_voices_go_on_either_side_of_the_staff() {
    let wedge = |t: &str, y: i32| format!("<direction><direction-type><wedge type=\"{t}\" default-y=\"{y}\"/></direction-type></direction>");
    // Numbered alike, as some programs do, and the one below ends first.
    let one = [wedge("crescendo", 30), wedge("diminuendo", -60), note("C", 4, "half", ""), wedge("stop", -60), note("D", 4, "half", ""), wedge("stop", 30)];
    // By itself, or the same on both sides, it is for everyone.
    let two = [wedge("crescendo", 30), note("E", 4, "half", ""), wedge("stop", 30), wedge("crescendo", 30), wedge("crescendo", -60), note("F", 4, "half", ""), wedge("stop", 30), wedge("stop", -60)];
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{}</measure><measure number=\"2\">{}</measure>", one.concat(), two.concat())).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let there = |s: &Score| [0, 1].map(|m| s.parts[0].staves[0].measures[m].directions.clone());
    let half = Frac::new(1, 2);
    let hair = |at, shape, len, above| Direction { above, ..Direction::new(at, DirectionKind::Hairpin { words: None, shape, len }) };
    let (louder, softer) = (Hairpin::Crescendo, Hairpin::Diminuendo);
    let mut got = there(&i.score);
    got[0].sort_by_key(|d| !d.above);
    assert_eq!(got[0], [hair(Frac::ZERO, louder, Frac::ONE, true), hair(Frac::ZERO, softer, half, false)]);
    assert_eq!(got[1], [hair(Frac::ZERO, louder, half, false), hair(half, louder, half, false)]);
    let mut again = there(&back(&i.score).score);
    again[0].sort_by_key(|d| !d.above);
    assert_eq!(again, got);
}

#[test]
fn measures_are_numbered_as_in_print() {
    let mut x = Document::new(Score::new("", vec![instrument("flute").unwrap()], 5, TimeSig::new(4, 4), Key::new(0)));
    x.edit(|t| t.set_length(0, Frac::new(1, 4)) && t.set_length(2, Frac::new(3, 4)) && t.set_length(3, Frac::new(1, 4)));
    let text = to_musicxml(x.score());
    let numbers: Vec<&str> = text.split("<measure number=\"").skip(1).map(|m| m.split('"').next().unwrap()).collect();
    assert_eq!(numbers, ["0", "1", "2", "X4", "3"]);
    let lens = |s: &Score| s.measures.iter().map(MeasureInfo::len).collect::<Vec<_>>();
    assert_eq!(lens(&back(x.score()).score), lens(x.score()));
}

#[test]
fn stems_and_slurs_put_by_hand_are_written() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let on = |q| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(q, 4) };
    doc.edit(|t| {
        for q in 0..2 {
            t.enter(on(q), Dur::new(Base::Quarter), &["C5".parse().unwrap()]);
        }
        t.toggle_slur(on(0), on(1));
    });
    let plain = to_musicxml(doc.score());
    assert!(!plain.contains("<stem>") && !plain.contains("placement=\"below\""));
    doc.edit(|t| {
        t.set_stem(on(1), Some(Way::Up));
        t.set_slur_way(SlurId::Slur(on(0)), Some(Way::Down));
    });
    let set = to_musicxml(doc.score());
    assert_eq!(set.matches("<stem>up</stem>").count(), 1);
    assert!(set.contains("<slur type=\"start\" number=\"1\" placement=\"below\"/>"));
    assert_eq!(back(doc.score()).lost, Vec::<String>::new());
}

#[test]
fn fingerings_belong_to_one_note_of_a_chord() {
    let violin = instrument("violin").unwrap();
    let mut doc = Document::new(Score::new("", vec![violin], 2, TimeSig::new(4, 4), Key::new(0)));
    let at = |n| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(n, 4) };
    let p = |s: &str| s.parse::<Pitch>().unwrap();
    doc.edit(|t| {
        t.enter(at(0), Dur::new(Base::Quarter), &[p("D4"), p("B4"), p("G5")]);
        t.enter(at(1), Dur::new(Base::Quarter), &[p("A4")]);
        t.set_finger(at(0), None, p("B4"), Finger::new(1));
        t.set_finger(at(0), None, p("G5"), Finger::new(2));
        t.set_finger(at(1), None, p("A4"), Some(Finger::THUMB));
        t.set_string(at(1), None, p("A4"), Some(3));
        t.set_string(at(0), None, p("D4"), Some(4));
    });
    let i = back(doc.score());
    assert_eq!((i.lost.len(), i.score.voice(at(0).staff, 0, 0)), (0, doc.score().voice(at(0).staff, 0, 0)));
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    // Two on one note can't both be kept.
    let two = note("C", 8, "whole", "<notations><technical><fingering>1</fingering><fingering>3</fingering></technical></notations>");
    let read = from_musicxml(self::doc(&format!("<measure number=\"1\">{START}{two}</measure>")).as_bytes()).unwrap();
    assert_eq!(read.lost.len(), 1);
}

#[test]
fn beams_and_stems_are_by_hand_only_where_the_rules_differ() {
    let e = |step: &str, stem: &str, beam: &str| note(step, 1, "eighth", &format!("<stem>{stem}</stem>{}", if beam.is_empty() { String::new() } else { format!("<beam number=\"1\">{beam}</beam>") }));
    let usual = ["begin", "continue", "continue", "end"].map(|b| e("C", "down", b)).concat();
    // Two by two, then one alone and a stem the wrong way.
    let other = [e("C", "down", "begin"), e("C", "down", "end"), e("C", "down", ""), e("C", "up", "")].concat();
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{usual}{other}</measure>")).as_bytes()).unwrap();
    let id = StaffId { part: 0, staff: 0 };
    let set = |s: &Score| s.voice(id, 0, 0).iter().map(|e| (e.set.beam, e.set.stem)).collect::<Vec<_>>();
    let plain = (Beaming::Usual, None);
    let apart = (Beaming::Apart, None);
    assert_eq!(set(&i.score), [plain, plain, plain, plain, plain, plain, apart, (Beaming::Apart, Some(Way::Up))]);
    assert_eq!(set(&back(&i.score).score), set(&i.score));

    // A file that has no beams at all says nothing about them.
    let bare = "C".repeat(8).chars().map(|c| note(&c.to_string(), 1, "eighth", "")).collect::<String>();
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{bare}</measure>")).as_bytes()).unwrap();
    assert_eq!(set(&i.score), [plain; 8]);
    let mut sung = Document::new(i.score);
    sung.edit(|t| (0..8).for_each(|n| {
        t.set_beaming(Loc { staff: id, measure: 0, voice: 0, at: Frac::new(n, 8) }, Beaming::Apart);
    }));
    let i = back(sung.score());
    assert_eq!(set(&i.score), [plain, apart, apart, apart, plain, apart, apart, apart]);
    // Neither does one with beams as usual, across the beats of a tuplet or not.
    let i = back(&demo());
    assert!(i.score.parts.iter().flat_map(|p| &p.staves).flat_map(|s| &s.measures).flat_map(|m| m.voices.iter().flatten()).all(|e| e.set == ByHand::default()));
}

#[test]
fn cues_find_the_part_they_show() {
    let parts = ["flute", "horn-f", "timpani", "double-bass", "snare-drum", "percussion"].map(|i| instrument(i).unwrap());
    let mut doc = Document::new(Score::new("", parts.to_vec(), 5, TimeSig::new(4, 4), Key::new(-3)));
    let staff = |part| StaffId { part, staff: 0 };
    let at = |part, measure, n| Loc { staff: staff(part), measure, voice: 0, at: Frac::new(n, 4) };
    let p = |s: &str| s.parse::<Pitch>().unwrap();
    doc.edit(|t| {
        for m in 0..4 {
            t.enter(at(0, m, 0), Dur::new(Base::Half), &[p("Eb5"), p("G5")]);
            t.enter(at(0, m, 2), Dur::new(Base::Eighth), &[p("F5")]);
            // An octave lower but for the rhythm.
            t.enter(at(2, m, 0), Dur::new(Base::Whole), &[p("Eb3")]);
            t.enter(at(4, m, 1), Dur::new(Base::Quarter), &[p("B4")]);
        }
        // For a transposing player, one who reads another clef, and one from the drums.
        t.set_cue(staff(1), 0..2, Some(staff(0)));
        t.set_cue(staff(3), 1..3, Some(staff(0)));
        t.set_cue(staff(3), 3..4, Some(staff(2)));
        t.set_cue(staff(1), 2..4, Some(staff(4)));
        t.set_cue(staff(5), 0..2, Some(staff(4)));
        t.set_cue(staff(5), 2..4, Some(staff(0)));
    });
    let i = back(doc.score());
    let cues = |s: &Score| [1, 3, 5].map(|part| s.parts[part].staves[0].measures.iter().map(|m| m.cue).collect::<Vec<_>>());
    assert_eq!((i.lost, cues(&i.score)), (vec![], cues(doc.score())));

    // One that nobody plays can't be kept, but nor does it become a note.
    let i = from_musicxml(self::doc(&format!("<measure number=\"1\">{START}{}</measure>", note("C", 8, "whole", "").replace("<note>", "<note><cue/>"))).as_bytes()).unwrap();
    assert_eq!(i.lost, ["cue notes that no other part has (1)"]);
    assert!(i.score.staff_measure(staff(0), 0).is_silent());
}

#[test]
fn sides_of_slurs_are_by_hand_only_where_the_rules_differ() {
    let id = StaffId { part: 0, staff: 0 };
    // Stems up in the first pair and down in the second. Other programs say the side either way.
    let slur = |kind: &str, side: &str| format!("<notations><slur number=\"1\" type=\"{kind}\" {side}/></notations>");
    let read = |a: &str, b: &str| {
        let low = |more: String| note("E", 2, "quarter", &more).replace("<octave>5", "<octave>4");
        let notes = [low(slur("start", a)), low(slur("stop", "")), note("C", 2, "quarter", &slur("start", b)), note("C", 2, "quarter", &slur("stop", ""))];
        from_musicxml(doc(&format!("<measure number=\"1\">{START}{}</measure>", notes.concat())).as_bytes()).unwrap().score
    };
    let ways = |s: &Score| [0, 2].map(|i| s.voice(id, 0, 0)[i].set.slur);
    assert_eq!(ways(&read("placement=\"below\"", "orientation=\"over\"")), [None, None]);
    let turned = read("orientation=\"over\"", "placement=\"below\"");
    assert_eq!(ways(&turned), [Some(Way::Up), Some(Way::Down)]);
    assert_eq!(ways(&back(&turned).score), ways(&turned));

    // Between two staves, where slurs go over unless all stems are up.
    let piano = instrument("piano").unwrap();
    let mut d = Document::new(Score::new("", vec![piano], 1, TimeSig::new(4, 4), Key::new(0)));
    let at = |staff, n| Loc { staff: StaffId { part: 0, staff }, measure: 0, voice: 0, at: Frac::new(n, 4) };
    d.edit(|t| {
        t.enter(at(0, 0), Dur::new(Base::Half), &["C5".parse().unwrap()]);
        t.enter(at(1, 2), Dur::new(Base::Half), &["C3".parse().unwrap()]);
        assert!(t.toggle_leap(at(0, 0), at(1, 2)));
    });
    let leap = SlurId::Leap(at(0, 0), at(1, 2));
    assert_eq!(back(d.score()).score.slur_shape(leap).way, None);
    d.edit(|t| t.set_slur_way(leap, Some(Way::Down)));
    assert_eq!(back(d.score()).score.slur_shape(leap).way, Some(Way::Down));
}

#[test]
fn how_beats_go_together_is_told_from_the_beams() {
    let staff = StaffId { part: 0, staff: 0 };
    let there_and_back = |time: TimeSig, groups: &[&str], full: &[bool], edit: &dyn Fn(&mut Tx)| {
        let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], groups.len(), time, Key::new(0)));
        doc.edit(|t| {
            for (m, g) in groups.iter().enumerate() {
                assert!(t.set_time(m, time.grouped(g.parse().unwrap(), false).unwrap()));
                for i in 0..if full[m] { time.len().num() * 8 / time.len().den() } else { 0 } {
                    t.enter(Loc { staff, measure: m, voice: 0, at: Frac::new(i, 8) }, Dur::new(Base::Eighth), &["A4".parse().unwrap()]);
                }
            }
            edit(t);
        });
        let i = back(doc.score());
        assert_eq!(i.lost, Vec::<String>::new());
        let by_hand = i.score.parts[0].staves[0].measures.iter().flat_map(|m| &m.voices[0]).filter(|e| e.set.beam != Beaming::Usual).count();
        (i.score.measures.iter().map(|m| m.time.groups.to_string()).collect::<Vec<_>>(), by_hand)
    };
    let nothing = |_: &mut Tx| {};
    // Measures without beams go like their neighbours.
    let (found, by_hand) = there_and_back(TimeSig::new(7, 8), &["3+2+2", "3+2+2", "3+2+2", "2+3+2", ""], &[false, true, false, true, true], &nothing);
    assert_eq!((found, by_hand), (["3+2+2", "3+2+2", "3+2+2", "2+3+2", ""].map(String::from).to_vec(), 0));
    assert_eq!(there_and_back(TimeSig::new(9, 8), &["2+2+2+3", "2+2+2+3"], &[true, false], &nothing).0, ["2+2+2+3", "2+2+2+3"]);
    assert_eq!(there_and_back(TimeSig::new(5, 4), &["2+3"], &[true], &nothing).0, ["2+3"]);
    assert_eq!(there_and_back(TimeSig::new(8, 8), &["4+4"], &[true], &nothing).0, ["4+4"]);
    // One beam parted by hand is just that.
    let part = |t: &mut Tx| { t.set_beaming(Loc { staff, measure: 0, voice: 0, at: Frac::new(1, 8) }, Beaming::Apart); };
    let (found, by_hand) = there_and_back(TimeSig::new(9, 8), &[""], &[true], &part);
    assert_eq!((found, by_hand), (vec![String::new()], 1));
}

#[test]
fn a_line_from_staff_to_staff_is_one_voice() {
    let mut doc = Document::new(Score::new("", vec![instrument("harp").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let on = |staff, m, n| Loc { staff: StaffId { part: 0, staff }, measure: m, voice: 0, at: Frac::new(n, 8) };
    doc.edit(|t| {
        for (n, name) in ["C3", "G3", "E4", "C5"].into_iter().enumerate() {
            t.enter(on(1, 0, n as i64), Dur::new(Base::Eighth), &[name.parse().unwrap()]);
        }
        t.enter(on(0, 1, 0), Dur::new(Base::Half), &["C5".parse().unwrap()]);
        t.enter(on(1, 1, 0), Dur::new(Base::Half), &["C3".parse().unwrap()]);
        t.set_cross(on(1, 0, 2), -1);
        t.set_cross(on(1, 0, 3), -1);
        t.set_dynamic(on(1, 0, 2), Some(Dynamic::F));
        t.toggle_slur(on(1, 0, 0), on(1, 0, 3));
    });
    let import = back(doc.score());
    assert_eq!(import.lost, Vec::<String>::new());
    assert_eq!(import.score.parts[0].staves, doc.score().parts[0].staves);
}

#[test]
fn two_voices_of_one_name_on_two_staves_are_not_one() {
    let n = |step, staff| note(step, 4, "whole", &format!("<voice>1</voice><staff>{staff}</staff>"));
    let bar = format!("{}<backup><duration>4</duration></backup>{}", n("C", 1), n("E", 2));
    let text = doc(&format!("<measure number=\"1\"><attributes><divisions>1</divisions><staves>2</staves></attributes>{bar}</measure>"));
    let s = interchange::read(text.as_bytes()).unwrap().score;
    for staff in 0..2 {
        let v = s.voice(StaffId { part: 0, staff }, 0, 0);
        assert_eq!((v.len(), v[0].notes.len(), v[0].set.cross), (1, 1, 0));
    }
}

#[test]
fn marks_on_grace_notes_are_kept() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let at = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
    let id = GraceId { after: false, index: 0 };
    let pitch = |s: &str| s.parse::<Pitch>().unwrap();
    doc.edit(|t| {
        t.enter(at, Dur::new(Base::Half), &[pitch("C5")]);
        t.set_graces(at, false, |g| {
            g.notes = vec![Grace::new(Dur::new(Base::N16), [pitch("A4"), pitch("F5")]), Grace::new(Dur::new(Base::N16), [pitch("B4")])];
            g.slur = true;
        });
        for a in [Articulation::Accent, Articulation::UpBow] {
            t.toggle_grace_articulation(at, id, a);
        }
        t.set_reminder(at, Some(id), pitch("F5"), Reminder::Bracketed);
        t.set_finger(at, Some(id), pitch("A4"), Finger::new(1));
        t.set_string(at, Some(id), pitch("A4"), Some(3));
    });
    let import = back(doc.score());
    assert_eq!(import.lost, Vec::<String>::new());
    assert_eq!(import.score.voice(at.staff, 0, 0), doc.score().voice(at.staff, 0, 0));
}

#[test]
fn fermatas_over_rests_survive() {
    let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap(), instrument("piano").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let at = |n: i64| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(n, 4) };
    doc.edit(|t| {
        t.enter(at(0), Dur::new(Base::Half), &["C5".parse().unwrap()]);
        t.toggle_articulation(at(2), Articulation::ShortFermata);
        t.set_fermata(at(0).staff, 1, Some(Articulation::Fermata));
        t.set_fermata(StaffId { part: 1, staff: 1 }, 0, Some(Articulation::LongFermata));
    });
    let i = from_musicxml(to_musicxml(doc.score()).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    assert!(i.score == *doc.score());
    assert!(score::from_json(&score::to_json(doc.score())).unwrap() == *doc.score());
}

#[test]
fn heads_of_notes_go_both_ways() {
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    let at = |n: i64| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(n, 4) };
    let p: Pitch = "D4".parse().unwrap();
    doc.edit(|t| (0..4).for_each(|n| assert!(t.enter(at(n), Dur::new(Base::Quarter), &[p]).is_some())));
    doc.edit(|t| {
        t.set_harmonic(at(0), true);
        t.set_head(at(1), None, p, Head::X);
        t.set_head(at(2), None, p, Head::Slash);
        t.set_head(at(3), None, p, Head::Triangle);
    });
    let xml = to_musicxml(doc.score());
    let back = from_musicxml(xml.as_bytes()).unwrap();
    assert_eq!(back.lost, Vec::<String>::new());
    let heads = |s: &Score| s.voice(at(0).staff, 0, 0).iter().flat_map(|e| e.notes.iter().map(|n| n.head)).collect::<Vec<_>>();
    assert_eq!(heads(&back.score), [Head::Normal, Head::Diamond, Head::X, Head::Slash, Head::Triangle]);
    // Others may say only how it is played.
    let said = xml.replace("<notehead filled=\"no\">diamond</notehead>", "<notations><technical><harmonic><artificial/><touching-pitch/></harmonic></technical></notations>");
    assert_ne!(said, xml);
    let back = from_musicxml(said.as_bytes()).unwrap();
    assert_eq!(heads(&back.score)[..2], [Head::Normal, Head::Diamond]);
    assert!(back.score.voice(at(0).staff, 0, 0)[0].artics.is_empty());
}

#[test]
fn a_cresc_with_dashes_goes_both_ways() {
    let line = |words: &str, shape, len| DirectionKind::Hairpin { shape, len, words: Some(words.into()) };
    let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 4, TimeSig::new(4, 4), Key::new(0)));
    let id = StaffId { part: 0, staff: 0 };
    let long = Direction::new(Frac::new(1, 2), line("più cresc.", Hairpin::Crescendo, Frac::new(3, 2)));
    let short = Direction::new(Frac::ZERO, line("dim.", Hairpin::Diminuendo, Frac::ONE));
    doc.edit(|t| {
        t.add_direction(id, 0, long.clone());
        t.add_direction(id, 2, short.clone());
    });
    let back = from_musicxml(to_musicxml(doc.score()).as_bytes()).unwrap();
    assert_eq!(back.lost, Vec::<String>::new());
    let there = |s: &Score| (0..4).flat_map(|m| s.staff_measure(id, m).directions.clone()).collect::<Vec<_>>();
    assert_eq!(there(&back.score), [long, short]);
}

#[test]
fn dashes_find_the_words_they_belong_to() {
    let direction = |what: &str| format!("<direction placement=\"below\"><direction-type>{what}</direction-type></direction>");
    let dashes = |way: &str| direction(&format!("<dashes type=\"{way}\" number=\"1\"/>"));
    let whole = note("C", 8, "whole", "");
    // Apart from the words, and begun again on the next system.
    let first = format!("{START}{}{}{whole}{}", direction("<words font-style=\"italic\">cresc.</words>"), dashes("start"), dashes("stop"));
    let second = format!("{}{whole}{}", dashes("start"), dashes("stop"));
    let measures = format!("<measure number=\"1\">{first}</measure><measure number=\"2\">{second}</measure><measure number=\"3\">{whole}</measure>");
    let i = from_musicxml(doc(&measures).as_bytes()).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let id = StaffId { part: 0, staff: 0 };
    let kinds: Vec<_> = i.score.staff_measure(id, 0).directions.iter().map(|d| d.kind.clone()).collect();
    assert_eq!(kinds, [DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: Frac::new(2, 1), words: Some("cresc.".into()) }]);
    // Dashes alone say nothing.
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{}{whole}{}</measure>", dashes("start"), dashes("stop"))).as_bytes()).unwrap();
    assert_eq!(i.lost.len(), 1, "{:?}", i.lost);
}

#[test]
fn a_divided_section_survives_and_a_piano_that_hides_a_hand_stays_a_piano() {
    let strings = ["violin", "cello", "piano"].map(|id| instrument(id).unwrap()).to_vec();
    let mut doc = Document::new(Score::new("Divisi", strings, 8, TimeSig::new(4, 4), Key::new(2)));
    doc.edit(|t| {
        for measure in 0..8 {
            for (part, notes) in [(0, "A4 C#5"), (1, "D3 F#3")] {
                let pitches: Vec<Pitch> = notes.split(' ').map(|p| p.parse().unwrap()).collect();
                t.enter(Loc { staff: StaffId { part, staff: 0 }, measure, voice: 0, at: Frac::ZERO }, Dur::new(Base::Whole), &pitches);
            }
        }
        t.divide(StaffId { part: 0, staff: 0 }, 2..5);
        t.divide(StaffId { part: 1, staff: 0 }, 0..1);
        // Again, and once more with nothing for the third to play.
        t.divide(StaffId { part: 1, staff: 0 }, 6..8);
        let third = t.divide(StaffId { part: 1, staff: 0 }, 6..8).unwrap();
        t.delete(Loc { staff: third, measure: 7, voice: 0, at: Frac::ZERO });
    });
    let got = back(doc.score());
    assert_eq!(got.lost, Vec::<String>::new());
    assert_eq!(got.score.parts[0], doc.score().parts[0]);
    assert_eq!(got.score.parts[1], doc.score().parts[1]);

    let hidden = to_musicxml(doc.score()).replacen("<staves>2</staves>", "<staves>2</staves><staff-details number=\"2\" print-object=\"no\"/>", 5);
    let piano = &from_musicxml(hidden.as_bytes()).unwrap().score.parts[2];
    assert_eq!((piano.instrument.clefs.len(), piano.staves.len()), (2, 2));
}

#[test]
fn ties_and_ornaments_of_grace_notes_survive() {
    let mut doc = Document::new(Score::new("Small", vec![instrument("horn-f").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)));
    let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
    let p = |s: &str| s.parse::<Pitch>().unwrap();
    let id = |after, index| GraceId { after, index };
    doc.edit(|t| {
        t.enter(loc, Dur::new(Base::Half), &[p("C4"), p("E4")]);
        t.set_graces(loc, false, |g| g.notes = vec![Grace::new(Dur::new(Base::Eighth), [p("G4")]), Grace::new(Dur::new(Base::Eighth), [p("E4"), p("G4")])]);
        t.set_graces(loc, true, |g| g.notes = vec![Grace::new(Dur::new(Base::N16), [p("D4")])]);
        assert!(t.toggle_grace_tie(loc, id(false, 0), p("G4")));
        assert!(t.toggle_grace_tie(loc, id(false, 1), p("E4")));
        // To nothing: the chord has no such note, and what comes after leads nowhere.
        assert!(!t.toggle_grace_tie(loc, id(false, 1), p("G4")));
        assert!(!t.toggle_grace_tie(loc, id(true, 0), p("D4")));
        t.set_grace_ornament(loc, id(false, 0), Some(OrnamentKind::Mordent));
        t.set_grace_ornament(loc, id(true, 0), Some(OrnamentKind::Trill));
    });
    let got = back(doc.score());
    assert_eq!(got.lost, Vec::<String>::new());
    assert_eq!(got.score.parts, doc.score().parts);
    assert_eq!(from_json(&to_json(doc.score())).unwrap(), *doc.score());
    // The tie goes when the note it leads to does.
    doc.edit(|t| t.repitch_grace(loc, id(false, 1), p("G4"), p("A4")));
    assert!(doc.score().event(loc).unwrap().grace_tie(id(false, 0), p("G4")).is_none());
}

#[test]
fn signs_to_repeat_measures_survive() {
    let id = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("Again", vec![instrument("violin").unwrap()], 8, TimeSig::new(4, 4), Key::new(0)));
    let p = |s: &str| s.parse::<Pitch>().unwrap();
    let at = |measure, n| Loc { staff: id, measure, voice: 0, at: Frac::new(n, 4) };
    doc.edit(|t| {
        for n in 0..4 {
            t.enter(at(0, n), Dur::new(Base::Quarter), &[p("C5")]);
            t.enter(at(1, n), Dur::new(Base::Quarter), &[p("D5")]);
        }
        t.toggle_articulation(at(1, 0), Articulation::Accent);
        t.set_dynamic(at(0, 0), Some(Dynamic::F));
        t.repeat_before(&[id], 2..4, 2);
        t.repeat_before(&[id], 5..7, 1);
    });
    let xml = to_musicxml(doc.score());
    // The notes are there for programs that don't know the signs.
    assert_eq!(xml.matches("<pitch>").count(), 16);
    let got = back(doc.score());
    assert_eq!(got.lost, Vec::<String>::new());
    assert_eq!(got.score.parts, doc.score().parts);
    // Where they aren't the same they stay.
    let other = xml.replacen("<measure-repeat type=\"start\">2", "<measure-repeat type=\"start\">1", 1);
    let got = from_musicxml(other.as_bytes()).unwrap();
    assert_eq!((got.score.repeats(id, 2), got.score.voice(id, 2, 0).len(), got.lost.len()), (None, 4, 1));
}
