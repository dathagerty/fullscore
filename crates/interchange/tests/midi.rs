use interchange::to_midi;
use score::*;

/// Tracks as (tick, bytes), with metas as FF, kind, body. Panics on anything malformed.
fn read(file: &[u8]) -> Vec<Vec<(u32, Vec<u8>)>> {
    assert_eq!(&file[..10], b"MThd\0\0\0\x06\0\x01");
    assert_eq!(u16::from_be_bytes([file[12], file[13]]), 960);
    let mut tracks = Vec::new();
    let mut at = 14;
    while at < file.len() {
        assert_eq!(&file[at..at + 4], b"MTrk");
        let len = u32::from_be_bytes(file[at + 4..at + 8].try_into().unwrap()) as usize;
        let body = &file[at + 8..at + 8 + len];
        at += 8 + len;
        let (mut i, mut now, mut out) = (0, 0, Vec::new());
        let number = |i: &mut usize| {
            let mut n = 0;
            loop {
                n = n << 7 | u32::from(body[*i] & 0x7F);
                *i += 1;
                if body[*i - 1] < 0x80 {
                    return n;
                }
            }
        };
        while i < body.len() {
            now += number(&mut i);
            let start = i;
            if body[i] == 0xFF {
                i += 2;
                let n = number(&mut i) as usize;
                out.push((now, [&body[start..start + 2], &body[i..i + n]].concat()));
                i += n;
            } else {
                i += if body[i] >> 4 == 0xC { 2 } else { 3 };
                out.push((now, body[start..i].to_vec()));
            }
        }
        assert_eq!(out.last().unwrap().1, [0xFF, 0x2F]);
        tracks.push(out);
    }
    assert_eq!(tracks.len(), usize::from(u16::from_be_bytes([file[10], file[11]])));
    tracks
}

/// (start, end, key, velocity) of each note, which must all be let go.
fn notes(track: &[(u32, Vec<u8>)]) -> Vec<(u32, u32, u8, u8)> {
    let mut out: Vec<(u32, u32, u8, u8)> = Vec::new();
    for (at, e) in track {
        match e[0] >> 4 {
            9 => {
                assert!(out.iter().all(|n| n.2 != e[1] || n.1 <= *at), "key {} pressed twice", e[1]);
                out.push((*at, u32::MAX, e[1], e[2]));
            }
            8 => out.iter_mut().find(|n| n.2 == e[1] && n.1 == u32::MAX).expect("let go of a key not down").1 = *at,
            _ => {}
        }
    }
    assert!(out.iter().all(|n| n.1 < u32::MAX));
    out
}
fn metas(track: &[(u32, Vec<u8>)], kind: u8) -> Vec<(u32, Vec<u8>)> {
    track.iter().filter(|e| e.1[..2] == [0xFF, kind]).map(|e| (e.0, e.1[2..].to_vec())).collect()
}
fn settings(track: &[(u32, Vec<u8>)], status: u8) -> Vec<(u32, u8)> {
    track.iter().filter(|e| e.1[0] >> 4 == status).map(|e| (e.0, e.1[e.1.len() - 1])).collect()
}

fn blank(ids: &[&str], measures: usize) -> Document {
    Document::new(Score::new("Test", ids.iter().map(|i| instrument(i).unwrap()).collect(), measures, TimeSig::new(4, 4), Key::new(-3)))
}
fn loc(measure: usize, voice: usize) -> Loc {
    Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice, at: Frac::ZERO }
}
fn write(doc: &mut Document, at: Loc, notes: &[(&str, &str)]) {
    let mut at = at;
    doc.edit(|t| {
        for (pitch, dur) in notes {
            at = t.enter(at, dur.parse().unwrap(), &[pitch.parse().unwrap()]).unwrap_or(at);
        }
    });
}

#[test]
fn notes_stay_on_the_beat_whatever_the_tempo() {
    let mut doc = blank(&["flute"], 3);
    write(&mut doc, loc(0, 0), &[("C5", "1/4"), ("D5", "1/4"), ("E5", "1/2"), ("F5", "1/2"), ("G5", "1/2"), ("A5", "1/1")]);
    doc.edit(|t| {
        t.set_info(0, |i| i.tempo = Some(Tempo { text: "Largo".into(), quarters: 50.0 }));
        t.set_info(1, |i| i.tempo = Some(Tempo { text: String::new(), quarters: 173.0 }));
        t.set_info(2, |i| i.rehearsal = Some("B".into()));
    });
    let tracks = read(&to_midi(doc.score()));
    let starts: Vec<u32> = notes(&tracks[1]).iter().map(|n| n.0).collect();
    assert_eq!(starts, [0, 960, 1920, 3840, 5760, 7680]);
    let tempo: Vec<(u32, u32)> = metas(&tracks[0], 0x51).iter().map(|m| (m.0, u32::from_be_bytes([0, m.1[0], m.1[1], m.1[2]]))).collect();
    assert_eq!(tempo, [(0, 1_200_000), (3840, 346_821)]);
    assert_eq!(metas(&tracks[0], 0x06), [(7680, b"B".to_vec())]);
    assert_eq!(metas(&tracks[0], 0x59), [(0, vec![(-3i8) as u8, 0])]);
    assert_eq!(tracks[0].last().unwrap().0, 11520);
}

#[test]
fn a_pickup_does_not_push_later_barlines_out_of_place() {
    let mut score = blank(&["flute"], 3).score().clone();
    score.measures[0].actual = Some(Frac::new(1, 8));
    let tracks = read(&to_midi(&score));
    assert_eq!(metas(&tracks[0], 0x58), [(0, vec![1, 3, 24, 8]), (480, vec![4, 2, 24, 8])]);
}

#[test]
fn a_held_note_swells_by_controller_and_others_by_velocity() {
    let mut doc = blank(&["horn-f"], 3);
    write(&mut doc, loc(0, 0), &[("C4", "1/1"), ("D4", "1/2"), ("E4", "1/2"), ("F4", "1/1")]);
    doc.edit(|t| {
        t.set_dynamic(loc(0, 0), Some(Dynamic::P));
        t.set_dynamic(loc(1, 0), Some(Dynamic::F));
        let kind = DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::new(1, 1) };
        t.add_direction(loc(0, 0).staff, 0, Direction::new(Frac::ZERO, kind));
        t.set_dynamic(loc(2, 0), Some(Dynamic::Pp));
    });
    let tracks = read(&to_midi(doc.score()));
    let velocities: Vec<u8> = notes(&tracks[1]).iter().map(|n| n.3).collect();
    assert!(velocities[0] >= 90, "struck for the end of the swell: {velocities:?}");
    assert_eq!(velocities[1..], [96, 96, 34]);
    let turns: Vec<(u32, u8)> = settings(&tracks[1], 0xB).into_iter().skip(1).collect();
    let loud = f32::from(velocities[0]) * f32::from(turns[0].1) / 127.0;
    assert!((loud - 50.0).abs() < 1.0, "begins piano: {loud}");
    let swell: Vec<u8> = turns.iter().filter(|t| t.0 < 3840).map(|t| t.1).collect();
    assert!(swell.is_sorted() && swell.len() > 30);
    assert_eq!(turns.last().unwrap().1, 127, "and is open again for what follows");
}

#[test]
fn plucking_changes_the_sound_and_back() {
    let mut doc = blank(&["violin", "double-bass"], 3);
    write(&mut doc, loc(0, 0), &[("C5", "1/1"), ("D5", "1/1"), ("E5", "1/1")]);
    doc.edit(|t| {
        for (m, w) in [(1, "pizz."), (2, "arco")] {
            t.add_direction(loc(m, 0).staff, m, Direction::new(Frac::ZERO, DirectionKind::Technique(w.into())));
        }
    });
    let tracks = read(&to_midi(doc.score()));
    assert_eq!(settings(&tracks[1], 0xC), [(0, 48), (3840, 45), (7680, 48)]);
}

#[test]
fn two_voices_on_one_key_share_it() {
    let mut doc = blank(&["flute"], 1);
    write(&mut doc, loc(0, 0), &[("C5", "1/4"), ("C5", "1/4"), ("D5", "1/2")]);
    write(&mut doc, loc(0, 1), &[("C5", "1/1")]);
    let tracks = read(&to_midi(doc.score()));
    let c: Vec<_> = notes(&tracks[1]).into_iter().filter(|n| n.2 == 72).collect();
    assert_eq!(c.iter().map(|n| n.0).collect::<Vec<_>>(), [0, 960]);
    assert_eq!(c[0].1, 960);
    assert!(c[1].1 > 3600, "the long note is still held: {c:?}");
}

#[test]
fn an_orchestra_fits_in_sixteen_channels() {
    let score = demo();
    let tracks = read(&to_midi(&score));
    assert_eq!(tracks.len(), score.parts.len() + 1);
    let mut seen = std::collections::HashMap::new();
    let mut places = std::collections::HashSet::new();
    for (track, part) in tracks[1..].iter().zip(&score.parts) {
        let channel = track.iter().find(|e| e.1[0] < 0xF0).unwrap().1[0] & 0xF;
        assert!(track.iter().all(|e| e.1[0] == 0xFF || e.1[0] & 0xF == channel));
        assert_eq!(channel == 9, part.instrument.is_kit());
        assert_eq!(*seen.entry(channel).or_insert(part.instrument.program), part.instrument.program, "strangers on one channel");
        assert!(places.insert((metas(track, 0x21)[0].1[0], channel)), "nobody else has the same port and channel");
        assert!(metas(track, 0x03)[0].1.is_ascii());
        notes(track);
    }
    let strings = score.parts.iter().filter(|p| p.instrument.family == Family::Strings).count();
    let used = |t: &Vec<(u32, Vec<u8>)>| t.iter().find(|e| e.1[0] < 0xF0).unwrap().1[0] & 0xF;
    let apart: std::collections::HashSet<u8> = tracks[tracks.len() - strings..].iter().map(used).collect();
    assert_eq!((strings, apart.len()), (5, 4), "only the violins share, so that plucking stays where it belongs");
}

#[test]
fn repeats_are_written_out() {
    let mut doc = blank(&["flute"], 3);
    write(&mut doc, loc(0, 0), &[("C5", "1/1"), ("D5", "1/1"), ("E5", "1/1")]);
    doc.edit(|t| {
        t.set_ending(1..2, &[1]);
        t.set_ending(2..3, &[2]);
        t.set_info(1, |i| i.tempo = Some(Tempo { text: String::new(), quarters: 60.0 }));
    });
    let tracks = read(&to_midi(doc.score()));
    let keys: Vec<(u32, u8)> = notes(&tracks[1]).iter().map(|n| (n.0 / 3840, n.2)).collect();
    assert_eq!(keys, [(0, 72), (1, 74), (2, 72), (3, 76)]);
    let tempo: Vec<u32> = metas(&tracks[0], 0x51).iter().map(|m| m.0 / 3840).collect();
    assert_eq!(tempo, [0, 1, 2], "the usual speed comes back with the repeat");
    assert_eq!(tracks[0].last().unwrap().0, 4 * 3840);
}

#[test]
fn percussion_shares_the_channel_kept_for_it() {
    let mut doc = blank(&["flute", "snare-drum", "tom-toms"], 1);
    let on = |part| Loc { staff: StaffId { part, staff: 0 }, ..loc(0, 0) };
    write(&mut doc, on(0), &[("C5", "1/1")]);
    write(&mut doc, on(1), &[("B4", "1/2"), ("B#4", "1/2")]);
    let channels = |tracks: &[Vec<(u32, Vec<u8>)>]| -> Vec<Vec<u8>> {
        let of = |t: &Vec<(u32, Vec<u8>)>| t.iter().filter(|e| e.1[0] >> 4 == 9).map(|e| e.1[0] & 15).collect();
        tracks.iter().map(of).filter(|c: &Vec<u8>| !c.is_empty()).collect()
    };
    let tracks = read(&to_midi(doc.score()));
    assert_eq!(channels(&tracks), [vec![0], vec![9, 9]]);
    let drums = &tracks[2];
    assert_eq!(notes(drums).iter().map(|n| n.2).collect::<Vec<_>>(), [38, 37]);
    let kits = |t: &[(u32, Vec<u8>)]| t.iter().filter(|e| e.1[0] == 0xC9).map(|e| e.1[1]).collect::<Vec<_>>();
    assert_eq!(kits(drums), [48]);
    // The kit for orchestras has kettledrums for toms, so then everything uses the standard one.
    write(&mut doc, on(2), &[("E5", "1/1")]);
    let tracks = read(&to_midi(doc.score()));
    assert_eq!((kits(&tracks[2]), kits(&tracks[3])), (vec![0], vec![0]));
}

#[test]
fn each_time_through_a_repeat_has_its_own_verse() {
    let staff = StaffId { part: 0, staff: 0 };
    let mut doc = Document::new(Score::new("", vec![instrument("bass").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    for measure in 0..2 {
        let loc = Loc { staff, measure, voice: 0, at: Frac::ZERO };
        doc.edit(|t| t.enter(loc, Dur::new(Base::Whole), &[Pitch::new(Step::C, 0, 3)])).unwrap();
        doc.edit(|t| t.set_syllable(loc, 0, Some((["A", "men"][measure], [Follow::Hyphen, Follow::Space][measure]))));
    }
    doc.edit(|t| t.set_syllable(Loc { staff, measure: 0, voice: 0, at: Frac::ZERO }, 1, Some(("O", Follow::Space))));
    doc.edit(|t| t.repeat(0..2));
    let words = metas(&read(&to_midi(doc.score()))[1], 0x05);
    let words: Vec<(u32, String)> = words.into_iter().map(|(at, t)| (at, String::from_utf8(t).unwrap())).collect();
    let expected = [(0, "A-"), (3840, "men "), (7680, "O "), (11520, "men ")];
    assert_eq!(words, expected.map(|(at, t)| (at, t.to_string())));
}

#[test]
fn words_that_begin_at_a_later_verse_are_sung_all_the_same() {
    let at = |measure| Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice: 0, at: Frac::ZERO };
    let mut doc = Document::new(Score::new("", vec![instrument("bass").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| for (m, verse) in [(0, 1), (1, 2)] {
        t.enter(at(m), Dur::new(Base::Whole), &[Pitch::new(Step::C, 0, 3)]);
        t.set_syllable(at(m), verse, Some((["Sing", "on"][m], Follow::Space)));
    });
    let words = metas(&read(&to_midi(doc.score()))[1], 0x05);
    assert_eq!(words, [(0, b"Sing ".to_vec()), (3840, b"on ".to_vec())]);
}

#[test]
fn a_change_of_instrument_changes_the_program() {
    let mut doc = blank(&["flute"], 4);
    for m in 0..4 {
        write(&mut doc, loc(m, 0), &[("C5", "1/1")]);
    }
    doc.edit(|t| {
        t.set_instrument(0, 1, instrument("piccolo").unwrap());
        t.set_instrument(0, 3, instrument("snare-drum").unwrap());
    });
    let file = read(&to_midi(doc.score()));
    let bar = notes(&file[1])[1].0;
    let programs = settings(&file[1], 0xC);
    assert_eq!(programs[..2], [(0, 73), (bar, 72)]);
    assert_eq!(programs[2].0, bar * 3, "the kit, on the channel for drums");
    let struck: Vec<(u8, u8)> = file[1].iter().filter(|e| e.1[0] & 0xF0 == 0x90).map(|e| (e.1[0], e.1[1])).collect();
    assert_eq!(struck, [(0x90, 72), (0x90, 72), (0x90, 72), (0x99, 38)]);
}

/// Where each part's notes start and how long they are, ties joined.
fn sounding(s: &Score, part: usize) -> Vec<(Frac, i32, Frac)> {
    let mut out = Vec::new();
    for staff in 0..s.parts[part].staves.len() {
        for v in 0..VOICES {
            let mut open: Vec<(Frac, i32, Frac)> = Vec::new();
            let mut start = Frac::ZERO;
            for m in 0..s.measures.len() {
                for (at, e) in with_onsets(s.voice(StaffId { part, staff }, m, v)) {
                    for n in e.all_notes() {
                        let key = n.pitch.midi();
                        let tied = open.iter().position(|o| o.1 == key).map(|i| open.remove(i));
                        let mut now = tied.unwrap_or((start + at, key, Frac::ZERO));
                        now.2 += e.dur.len();
                        if n.tie { open.push(now) } else { out.push(now) }
                    }
                }
                start += s.measures[m].len();
            }
        }
    }
    out.sort();
    out
}

#[test]
fn a_score_comes_back_from_midi() {
    let mut doc = Document::new(demo());
    doc.edit(|t| t.set_time(4, TimeSig::new(3, 4)));
    // Trills and tremolos are many notes in MIDI, and stay so.
    let mut plain = doc.score().clone();
    for e in plain.parts.iter_mut().flat_map(|p| &mut p.staves).flat_map(|s| &mut s.measures).flat_map(|m| &mut m.voices).flatten() {
        e.tremolo = 0;
        e.alternate.clear();
        e.ornament = None;
    }
    let unfolded = perform::Unfolded::new(&plain);
    let before = &unfolded.score;
    let back = interchange::from_midi(&to_midi(&plain)).unwrap().score;
    let names = |s: &Score| s.parts.iter().map(|p| p.instrument.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&back), names(before));
    assert_eq!(back.header.title, before.header.title);
    let shape = |s: &Score| s.measures.iter().map(|m| (m.time, m.len(), m.key)).collect::<Vec<_>>();
    assert_eq!(shape(&back), shape(before));
    for p in 0..before.parts.len() {
        let (a, b) = (sounding(before, p), sounding(&back, p));
        // Strokes on a drum have no length to speak of.
        let kit = before.parts[p].instrument.is_kit();
        let same = a.iter().filter(|n| b.iter().any(|m| m == *n || kit && (m.0, m.1) == (n.0, n.1))).count();
        assert!(same * 10 >= a.len() * 9, "{same} of {} notes of part {p}", a.len());
    }
}

/// A file with a division of 480 and these tracks.
fn file(tracks: &[&[u8]]) -> Vec<u8> {
    let mut out = [&b"MThd\0\0\0\x06\0\x01\0"[..], &[tracks.len() as u8], &480u16.to_be_bytes()].concat();
    for t in tracks {
        out.extend(b"MTrk");
        out.extend((t.len() as u32).to_be_bytes());
        out.extend(*t);
    }
    out
}

#[test]
fn other_programs_write_midi_their_own_way() {
    // Notes are let go by striking them with no force, without repeating what a message is.
    let quarter = [0x83, 0x60];
    let line = |keys: &[u8], channel: u8| {
        let mut t = Vec::new();
        for (i, k) in keys.iter().enumerate() {
            t.push(0);
            if i == 0 {
                t.push(0x90 | channel);
            }
            t.extend([*k, 80]);
            t.extend(quarter);
            t.extend([*k, 0]);
        }
        t
    };
    // Two tracks without names for a piano: its hands. A time signature, and one track cut off.
    let head = [0, 0xFF, 0x58, 4, 2, 2, 24, 8, 0, 0xFF, 0x51, 3, 0x07, 0xA1, 0x20, 0, 0xFF, 0x2F, 0];
    let (right, left) = (line(&[72, 74, 76, 77], 0), line(&[48, 50, 52, 53], 1));
    let s = interchange::from_midi(&file(&[&head, &right, &left])).unwrap().score;
    assert_eq!((s.parts.len(), s.parts[0].staves.len(), s.measures.len()), (1, 2, 2));
    assert_eq!(s.measures[0].time, TimeSig::new(2, 4));
    assert_eq!(s.measures[0].tempo.as_ref().unwrap().quarters, 120.0);
    let keys: Vec<i32> = sounding(&s, 0).iter().map(|n| n.1).collect();
    assert_eq!(keys, [48, 72, 50, 74, 52, 76, 53, 77]);
    // The tenth channel is for drums, whatever the track says.
    let s = interchange::from_midi(&file(&[&line(&[36, 38, 36, 38], 9)])).unwrap().score;
    assert!(s.parts[0].instrument.is_kit());
    assert_eq!(sounding(&s, 0).len(), 4);
}

#[test]
fn broken_midi_files_are_refused_or_read_as_far_as_they_go() {
    let whole = to_midi(&demo());
    for n in (0..whole.len()).step_by(whole.len() / 80) {
        let _ = interchange::from_midi(&whole[..n]);
        let mut odd = whole.clone();
        odd[n] ^= 0x55;
        let _ = interchange::from_midi(&odd);
    }
    assert!(interchange::from_midi(&file(&[])).is_err());
    assert!(interchange::from_midi(b"MThd").is_err());
}

#[test]
fn words_and_loudness_come_back_from_midi() {
    let mut doc = Document::new(Score::new("", vec![instrument("voice").unwrap(), instrument("violin").unwrap()], 6, TimeSig::new(4, 4), Key::new(0)));
    let at = |part: usize, measure: usize, beat: i64| Loc { staff: StaffId { part, staff: 0 }, measure, voice: 0, at: Frac::new(beat, 4) };
    let sung = [("Ky", Follow::Hyphen), ("ri", Follow::Hyphen), ("e", Follow::Space), ("e", Follow::Hyphen), ("le", Follow::Hyphen), ("i", Follow::Hyphen), ("son", Follow::Space)];
    doc.edit(|t| {
        for m in 0..6 {
            for beat in 0..4 {
                for part in 0..2 {
                    t.enter(at(part, m, beat), "1/4".parse().unwrap(), &["C5".parse().unwrap()]);
                }
            }
        }
        for (i, (text, follow)) in sung.iter().enumerate() {
            t.set_syllable(at(0, i / 4, (i % 4) as i64), 0, Some((text, *follow)));
        }
        t.set_dynamic(at(1, 0, 0), Some(Dynamic::P));
        t.set_dynamic(at(1, 2, 0), Some(Dynamic::Ff));
        t.toggle_articulation(at(1, 1, 2), Articulation::Accent);
        // Down again bit by bit.
        t.add_direction(at(1, 0, 0).staff, 3, Direction::new(Frac::ZERO, DirectionKind::Hairpin { words: None, shape: Hairpin::Diminuendo, len: Frac::new(1, 1) }));
        t.set_dynamic(at(1, 4, 0), Some(Dynamic::P));
    });
    let i = interchange::from_midi(&to_midi(doc.score())).unwrap();
    assert_eq!(i.lost, Vec::<String>::new());
    let events = |p: usize| (0..6).flat_map(|m| i.score.voice(at(p, 0, 0).staff, m, 0).iter().map(move |e| (m, e))).collect::<Vec<_>>();
    let words: Vec<(&str, Follow)> = events(0).iter().flat_map(|e| &e.1.lyrics).map(|s| (&s.text[..], s.follow)).collect();
    assert_eq!(words, sung);
    assert!(events(1).iter().all(|e| e.1.lyrics.is_empty()));
    let loud: Vec<(usize, Dynamic)> = events(1).iter().filter_map(|(m, e)| Some((*m, e.dynamic?))).collect();
    assert_eq!((&loud[..2], loud[loud.len() - 1].1), (&[(0, Dynamic::P), (2, Dynamic::Ff)][..], Dynamic::P));
    let pins = (0..6).flat_map(|m| &i.score.staff_measure(at(1, 0, 0).staff, m).directions).collect::<Vec<_>>();
    assert!(matches!(pins[..], [Direction { kind: DirectionKind::Hairpin { words: None, shape: Hairpin::Diminuendo, .. }, .. }]), "{pins:?} {loud:?}");
}
