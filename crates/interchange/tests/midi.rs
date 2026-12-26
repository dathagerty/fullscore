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
        let kind = DirectionKind::Hairpin { shape: Hairpin::Crescendo, len: Frac::new(1, 1) };
        t.add_direction(loc(0, 0).staff, 0, Direction { at: Frac::ZERO, kind, above: false });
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
            t.add_direction(loc(m, 0).staff, m, Direction { at: Frac::ZERO, kind: DirectionKind::Technique(w.into()), above: false });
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
