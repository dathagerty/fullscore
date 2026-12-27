use interchange::{ImportError, from_musescore, is_musescore, read};
use score::*;

fn staff(id: usize, measures: &str) -> String {
    format!("<Staff id=\"{id}\">{measures}</Staff>")
}

/// A file of version `version` with these parts and staves of music.
fn file(version: &str, parts: &str, music: &str) -> String {
    format!("<?xml version=\"1.0\"?><museScore version=\"{version}\"><Score><Style/>{parts}{music}</Score></museScore>")
}

const VIOLIN: &str = "<Part><Staff/><Instrument id=\"violin\"><longName>Violin</longName><trackName>Violin</trackName></Instrument></Part>";

fn violin(measures: &str) -> Score {
    let import = from_musescore(file("4.20", VIOLIN, &staff(1, measures)).as_bytes()).unwrap();
    assert_eq!(import.lost, Vec::<String>::new());
    import.score
}

/// A chord of one note, with something more in the chord and in the note.
fn note(kind: &str, pitch: i32, tpc: i32, chord: &str, more: &str) -> String {
    format!("<Chord><durationType>{kind}</durationType>{chord}<Note>{more}<pitch>{pitch}</pitch><tpc>{tpc}</tpc></Note></Chord>")
}

fn voice(s: &Score, staff: usize, measure: usize) -> &Vec<Event> {
    &s.parts[0].staves[staff].measures[measure].voices[0]
}

fn pitches(events: &[Event]) -> Vec<i32> {
    events.iter().flat_map(|e| &e.notes).map(|n| n.pitch.midi()).collect()
}

#[test]
fn notes_and_what_is_said_about_them_are_read() {
    let first = format!(
        "<Measure><voice><KeySig><concertKey>2</concertKey></KeySig><TimeSig><sigN>3</sigN><sigD>4</sigD></TimeSig>\
         <Tempo><tempo>1.4</tempo><text><b>Allegro</b> <sym>metNoteQuarterUp</sym> = 84</text></Tempo>\
         <Dynamic><subtype>mf</subtype></Dynamic>{}{}{}</voice></Measure>",
        note("quarter", 62, 16, "<Articulation><subtype>articStaccatoBelow</subtype></Articulation>", ""),
        note("quarter", 66, 20, "<Spanner type=\"Slur\"><Slur/><next><location><measures>1</measures><fractions>-1/4</fractions></location></next></Spanner>", ""),
        note("quarter", 69, 17, "", "<Spanner type=\"Tie\"><Tie/><next><location><measures>1</measures><fractions>-1/2</fractions></location></next></Spanner>"),
    );
    let second = format!(
        "<Measure><voice>{}{}</voice></Measure>",
        note("half", 69, 17, "<Spanner type=\"Slur\"><prev><location><measures>-1</measures><fractions>1/4</fractions></location></prev></Spanner>", ""),
        "<Fermata><subtype>fermataAbove</subtype></Fermata><Rest><durationType>quarter</durationType></Rest>",
    );
    let s = violin(&(first + &second));
    assert_eq!(s.measures[0].key, Key::new(2));
    assert_eq!((s.measures[0].time.beats, s.measures[0].time.unit), (3, 4));
    let tempo = s.measures[0].tempo.as_ref().unwrap();
    assert_eq!((&tempo.text[..], tempo.quarters), ("Allegro", 84.0));
    let events = voice(&s, 0, 0);
    assert_eq!(pitches(events), [62, 66, 69]);
    assert_eq!(events[0].artics, [Articulation::Staccato]);
    assert_eq!(events[0].dynamic, Some(Dynamic::Mf));
    assert!(events[1].slur_start && events[2].notes[0].tie);
    assert!(voice(&s, 0, 1)[0].slur_end);
    assert_eq!(voice(&s, 0, 1)[1].artics, [Articulation::Fermata]);
    assert_eq!(s.measures[1].barline, Barline::Final);
}

#[test]
fn transposing_instruments_sound_as_they_did() {
    let part = "<Part><Staff/><Instrument><longName>Clarinet in B♭</longName><trackName>B♭ Clarinet</trackName>\
                <transposeDiatonic>-1</transposeDiatonic><transposeChromatic>-2</transposeChromatic></Instrument></Part>";
    // Version 3 has the key as it is written for the player, version 4.2 also as it sounds.
    for (version, key) in [("3.02", "<accidental>2</accidental>"), ("4.20", "<concertKey>0</concertKey><actualKey>2</actualKey>")] {
        let music = format!("<Measure><voice><KeySig>{key}</KeySig>{}</voice></Measure>", note("whole", 60, 14, "", "<tpc2>16</tpc2>"));
        let s = from_musescore(file(version, part, &staff(1, &music)).as_bytes()).unwrap().score;
        assert_eq!(s.measures[0].key, Key::new(0), "{version}");
        assert_eq!(s.parts[0].instrument.id, "clarinet-bb");
        assert_eq!(s.parts[0].instrument.transposition, Interval::new(-1, -2));
        assert_eq!(voice(&s, 0, 0)[0].notes[0].pitch, Pitch::new(Step::C, 0, 4));
    }
}

#[test]
fn tuplets_graces_and_tremolos_are_read() {
    let grace = |kind: &str, pitch, tpc| note("16th", pitch, tpc, &format!("<{kind}/>"), "");
    let triplet = "<Tuplet><normalNotes>2</normalNotes><actualNotes>3</actualNotes><baseNote>eighth</baseNote></Tuplet>";
    // Those after a note are kept before it, the last first.
    let music = format!(
        "<Measure><voice>{triplet}{}{}{}<endTuplet/>{}{}{}{}{}{}</voice></Measure>",
        note("eighth", 60, 14, "", ""), note("eighth", 62, 16, "", ""), note("eighth", 64, 18, "", ""),
        grace("acciaccatura", 65, 13), grace("grace16after", 69, 17), grace("grace16after", 67, 15), note("quarter", 64, 18, "", ""),
        note("half", 60, 14, "<duration>1/4</duration><TremoloTwoChord><subtype>c32</subtype></TremoloTwoChord>", ""),
        note("half", 67, 15, "<duration>1/4</duration>", ""),
    );
    let s = violin(&music);
    let events = voice(&s, 0, 0);
    assert_eq!(events.iter().map(|e| e.dur.len()).collect::<Vec<_>>(), [Frac::new(1, 12), Frac::new(1, 12), Frac::new(1, 12), Frac::new(1, 4), Frac::new(1, 2)]);
    let graces = |g: &Graces| g.notes.iter().map(|g| g.notes[0].pitch.midi()).collect::<Vec<_>>();
    assert_eq!((graces(&events[3].before), graces(&events[3].after)), (vec![65], vec![67, 69]));
    assert!(events[3].before.slash);
    assert_eq!((events[4].tremolo, events[4].alternate[0].pitch.midi()), (3, 67));
}

#[test]
fn lines_reach_as_far_as_they_did() {
    let line = |kind: &str, body: &str, measures: i32| format!("<Spanner type=\"{kind}\"><{kind}>{body}</{kind}><next><location><measures>{measures}</measures></location></next></Spanner>");
    let music = format!(
        "<Measure><voice>{}{}{}</voice></Measure><Measure><voice>{}</voice></Measure><Measure><voice>{}</voice></Measure>",
        line("Ottava", "<subtype>8va</subtype>", 1), line("HairPin", "<subtype>0</subtype>", 2), note("whole", 72, 14, "", ""), note("whole", 72, 14, "", ""), note("whole", 72, 14, "", ""),
    );
    let s = violin(&music);
    // Their pitches are without the octave.
    assert_eq!((0..3).map(|m| pitches(voice(&s, 0, m))[0]).collect::<Vec<_>>(), [84, 72, 72]);
    let kinds: Vec<_> = s.parts[0].staves[0].measures[0].directions.iter().map(|d| &d.kind).collect();
    assert!(kinds.iter().any(|k| matches!(k, DirectionKind::Hairpin { shape: Hairpin::Crescendo, len, .. } if *len == Frac::new(2, 1))), "{kinds:?}");
}

#[test]
fn repeats_and_endings_are_read() {
    let volta = |n| format!("<Spanner type=\"Volta\"><Volta><endings>{n}</endings></Volta><next><location><measures>1</measures></location></next></Spanner>");
    let rest = "<Rest><durationType>measure</durationType><duration>4/4</duration></Rest>";
    let music = format!(
        "<Measure><startRepeat/><Marker><text>x</text><label>segno</label></Marker><voice>{rest}</voice></Measure>\
         <Measure><endRepeat>2</endRepeat><voice>{}{rest}</voice></Measure><Measure><voice>{}{rest}<BarLine><subtype>double</subtype></BarLine></voice></Measure>\
         <Measure><multiMeasureRest>2</multiMeasureRest><voice>{rest}</voice></Measure><Measure len=\"1/4\"><voice>{}</voice></Measure>",
        volta(1), volta(2), note("quarter", 60, 14, "", "")
    );
    let s = violin(&music);
    assert_eq!(s.measures.len(), 4);
    assert!(s.measures[0].repeat_start && s.measures[0].segno);
    assert_eq!(s.measures[1].repeat_end, Some(2));
    assert_eq!((&s.measures[1].ending[..], &s.measures[2].ending[..]), (&[1][..], &[2][..]));
    assert_eq!(s.measures[2].barline, Barline::Double);
    assert_eq!(s.measures[3].actual, Some(Frac::new(1, 4)));
}

#[test]
fn signs_to_repeat_a_measure_are_kept() {
    for (sign, place) in [("RepeatMeasure", ""), ("MeasureRepeat", "<measureRepeatCount>1</measureRepeatCount>")] {
        let again = format!("<Measure>{place}<voice><{sign}><subtype>1</subtype><durationType>measure</durationType></{sign}></voice></Measure>");
        let s = violin(&format!("<Measure><voice>{}{}</voice></Measure>{again}{again}", note("half", 60, 14, "", ""), note("half", 64, 18, "", "")));
        let id = StaffId { part: 0, staff: 0 };
        assert_eq!((0..3).map(|m| s.repeats(id, m)).collect::<Vec<_>>(), [None, Some(1), Some(1)], "{sign}");
        let full = s.written_out();
        assert_eq!((pitches(voice(&full, 0, 1)), pitches(voice(&full, 0, 2))), (vec![60, 64], vec![60, 64]), "{sign}");
    }
    // One for two measures.
    let again = |n: u8, sign: &str| format!("<Measure><measureRepeatCount>{n}</measureRepeatCount><voice>{sign}</voice></Measure>");
    let sign = "<MeasureRepeat><subtype>2</subtype><durationType>measure</durationType></MeasureRepeat>";
    let first: String = [60, 62].map(|p| format!("<Measure><voice>{}</voice></Measure>", note("whole", p, 14, "", ""))).concat();
    let s = violin(&format!("{first}{}{}", again(1, sign), again(2, "<Rest><durationType>measure</durationType></Rest>")));
    let id = StaffId { part: 0, staff: 0 };
    assert_eq!((2..4).map(|m| s.repeats(id, m)).collect::<Vec<_>>(), [Some(2), Some(2)]);
}

#[test]
fn drums_keep_their_places_and_sounds() {
    let part = "<Part><Staff><StaffType group=\"percussion\"/></Staff><Instrument><longName>Percussion</longName><useDrumset>1</useDrumset>\
                <Drum pitch=\"38\"><head>normal</head><line>3</line><name>Snare Drum</name></Drum>\
                <Drum pitch=\"49\"><head>cross</head><line>-2</line><name>Crash Cymbal</name></Drum><clef>PERC</clef></Instrument></Part>";
    let music = format!("<Measure><voice>{}{}</voice></Measure>", note("half", 38, 14, "", ""), note("half", 49, 14, "", ""));
    let s = from_musescore(file("3.02", part, &staff(1, &music)).as_bytes()).unwrap().score;
    let kit = &s.parts[0].instrument.kit;
    let drum = |i: usize| kit.iter().find(|d| d.at == voice(&s, 0, 0)[i].notes[0].pitch).unwrap();
    assert_eq!((drum(0).key, drum(1).key), (38, 49));
    // The snare in the third space, and the cymbal over the staff.
    assert_eq!((drum(0).at, drum(1).at), (Pitch::new(Step::C, 0, 5), Pitch::new(Step::A, 0, 5)));
}

#[test]
fn compressed_files_are_opened_and_parts_in_them_passed_over() {
    let whole = |pitch| file("4.20", VIOLIN, &staff(1, &format!("<Measure><voice>{}</voice></Measure>", note("whole", pitch, 14, "", ""))));
    let files = vec![("META-INF/container.xml".into(), b"<container/>".to_vec()), ("Excerpts/0_Violin/0_Violin.mscx".into(), whole(48).into_bytes()), ("Piece.mscx".into(), whole(60).into_bytes())];
    let zip = interchange::zip(files).unwrap();
    assert!(is_musescore(&zip));
    assert_eq!(pitches(voice(&read(&zip).unwrap().score, 0, 0)), [60]);
}

#[test]
fn what_is_no_such_file_is_refused() {
    let old = file("2.06", VIOLIN, &staff(1, "<Measure/>"));
    assert!(matches!(from_musescore(old.as_bytes()), Err(ImportError::Unsupported(_))));
    assert!(from_musescore(b"<museScore version=\"4.20\"><Score/></museScore>").is_err());
    assert!(from_musescore(b"<museScore").is_err());
    assert!(!is_musescore(b"<score-partwise/>"));
    // Numbers beyond all reason do no harm.
    let wild = "<location><fractions>1023/65521</fractions></location><location><fractions>1021/65519</fractions></location>".repeat(50);
    let music = format!("<Measure><voice>{wild}{}</voice></Measure>", note("quarter", 2_000_000_000, i32::MAX, "", ""));
    let _ = from_musescore(file("4.20", VIOLIN, &staff(1, &music)).as_bytes());
}

#[test]
fn notes_moved_to_the_other_staff_stay_in_their_voice() {
    let harp = "<Part><Staff/><Staff/><Instrument id=\"harp\"><longName>Harp</longName><trackName>Harp</trackName></Instrument></Part>";
    let rest = "<Rest><durationType>measure</durationType><duration>4/4</duration></Rest>";
    let run = [note("eighth", 48, 14, "", ""), note("eighth", 72, 14, "<staffMove>-1</staffMove>", ""), note("half", 48, 14, "", "")];
    let lower = format!("<Measure><voice>{}<Rest><durationType>quarter</durationType></Rest></voice></Measure>", run.concat());
    let upper = format!("<Measure><voice>{rest}</voice></Measure>");
    let import = from_musescore(file("4.20", harp, &(staff(1, &upper) + &staff(2, &lower))).as_bytes()).unwrap();
    assert_eq!(import.lost, Vec::<String>::new());
    let s = import.score;
    assert_eq!(pitches(voice(&s, 1, 0)), [48, 72, 48]);
    assert_eq!(voice(&s, 1, 0).iter().map(|e| e.set.cross).collect::<Vec<_>>(), [0, -1, 0, 0]);
    assert!(s.parts[0].staves[0].measures[0].is_silent());
}

#[test]
fn a_fermata_after_the_last_note_is_over_the_barline() {
    let one = |after: &str| format!("<Measure><voice>{}{after}</voice></Measure>", note("whole", 62, 16, "", ""));
    let s = violin(&(one("<Fermata><subtype>fermataLongAbove</subtype></Fermata>") + &one("")));
    assert_eq!(s.measures.iter().map(|m| m.fermata).collect::<Vec<_>>(), [Some(Articulation::LongFermata), None]);
    assert!(voice(&s, 0, 0)[0].artics.is_empty());
}
