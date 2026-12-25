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
    let grace = "<note><grace/><pitch><step>D</step><octave>5</octave></pitch><voice>1</voice></note>";
    let wedge = "<direction><direction-type><wedge type=\"crescendo\"/></direction-type></direction>";
    let i = from_musicxml(doc(&format!("<measure number=\"1\">{START}{wedge}{grace}{}</measure>", note("C", 8, "whole", ""))).as_bytes()).unwrap();
    assert_eq!(i.lost.len(), 2);
    assert!(i.lost.iter().any(|l| l.contains("grace")) && i.lost.iter().any(|l| l.contains("hairpin")));
    assert_eq!(i.score.parts[0].staves[0].measures[0].voices[0].len(), 1);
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
