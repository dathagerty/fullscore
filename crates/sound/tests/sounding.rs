use perform::Performance;
use score::*;
use sound::{Bank, Player, single};
use std::sync::{Arc, LazyLock};

static ORCHESTRA: LazyLock<Arc<Bank>> =
    LazyLock::new(|| Arc::new(Bank::new(&include_bytes!("../../../sounds/orchestra.sf3")[..]).unwrap()));
const RATE: f32 = 24000.0;

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut out = [&id[..], &(body.len() as u32).to_le_bytes(), body].concat();
    out.resize(out.len().next_multiple_of(2), 0);
    out
}
fn u16s(v: &[u16]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
fn named(name: &str, rest: &[u16]) -> Vec<u8> {
    let mut out = name.as_bytes().to_vec();
    out.resize(20, 0);
    out.extend(u16s(rest));
    out
}

/// A plain SF2 file with one looped sine wave of 441 Hz at A4 (key 69), plus these generators.
fn sine(gens: &[(u16, i16)]) -> Vec<u8> {
    let wave: Vec<u16> = (0..1000).map(|i| ((f64::from(i) * std::f64::consts::TAU / 100.0).sin() * 20000.0) as i16 as u16).collect();
    let mut g: Vec<u16> = gens.iter().flat_map(|g| [g.0, g.1 as u16]).collect();
    g.extend([54, 1, 53, 0]);
    let count = g.len() as u16 / 2;
    g.extend([0, 0]);
    let mut head = named("sine", &[]);
    for v in [0u32, 1000, 100, 900, 44100] {
        head.extend(v.to_le_bytes());
    }
    head.extend([69, 0, 0, 0, 1, 0]);
    head.extend([0; 46]);
    let pdta = [
        chunk(b"phdr", &[named("Sine", &[5, 0, 0, 0, 0, 0, 0, 0, 0]), named("EOP", &[0, 0, 1, 0, 0, 0, 0, 0, 0])].map(|mut x| { x.resize(38, 0); x }).concat()),
        chunk(b"pbag", &u16s(&[0, 0, 1, 0])),
        chunk(b"pmod", &[0; 10]),
        chunk(b"pgen", &u16s(&[41, 0, 0, 0])),
        chunk(b"inst", &[named("Sine", &[0]), named("EOI", &[1])].concat()),
        chunk(b"ibag", &u16s(&[0, 0, count, 0])),
        chunk(b"imod", &[0; 10]),
        chunk(b"igen", &u16s(&g)),
        chunk(b"shdr", &head),
    ]
    .concat();
    let body = [
        b"sfbk".to_vec(),
        chunk(b"LIST", &[b"sdta".to_vec(), chunk(b"smpl", &u16s(&wave))].concat()),
        chunk(b"LIST", &[b"pdta".to_vec(), pdta].concat()),
    ]
    .concat();
    chunk(b"RIFF", &body)
}

fn loudness(x: &[[f32; 2]]) -> f32 {
    (x.iter().flatten().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
fn hertz(x: &[[f32; 2]], rate: f32) -> f32 {
    let ups: Vec<usize> = (1..x.len()).filter(|i| x[i - 1][0] <= 0.0 && x[*i][0] > 0.0).collect();
    (ups.len() - 1) as f32 * rate / (ups[ups.len() - 1] - ups[0]) as f32
}
fn seconds(from: f32, to: f32) -> std::ops::Range<usize> {
    (from * RATE) as usize..(to * RATE) as usize
}

/// One note per instrument, a semibreve each measure at one quarter a second.
fn piece(ids: &[&str], pitch: &str, measures: usize) -> Document {
    let mut doc = Document::new(Score::new("", ids.iter().map(|i| instrument(i).unwrap()).collect(), measures, TimeSig::new(4, 4), Key::new(0)));
    doc.edit(|t| {
        t.set_info(0, |i| i.tempo = Some(Tempo { text: String::new(), quarters: 60.0 }));
        for part in 0..ids.len() {
            for measure in 0..measures {
                let at = Loc { staff: StaffId { part, staff: 0 }, measure, voice: 0, at: Frac::ZERO };
                t.enter(at, "1/1".parse().unwrap(), &[pitch.parse().unwrap()]);
            }
        }
    });
    doc
}
fn dynamic(doc: &mut Document, part: usize, d: Dynamic) {
    doc.edit(|t| t.set_dynamic(Loc { staff: StaffId { part, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO }, Some(d)));
}
fn player(doc: &Document) -> Player {
    let p = Player::new(ORCHESTRA.clone(), Arc::new(Performance::new(doc.score())), RATE);
    p.needs(0.0).iter().for_each(|n| ORCHESTRA.unpack(n.sample));
    p
}
fn play(p: &mut Player, seconds: f32) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; (seconds * RATE) as usize];
    p.render(&mut out);
    out
}

#[test]
fn plain_files_play_in_tune_for_as_long_as_a_note_is_held() {
    let bank = Bank::new(sine(&[(38, -1200)])).unwrap();
    assert_eq!(bank.presets().collect::<Vec<_>>(), [(0, 5, "Sine")]);
    let patch = bank.find(&[(20, 5), (0, 5)]).unwrap();
    for (key, want) in [(69, 441.0), (81, 882.0), (57, 220.5), (70, 467.2)] {
        let out = single(&bank, &patch, key, 100.0, 2.0, 3.0, 48000.0);
        let got = hertz(&out[4800..90000], 48000.0);
        assert!((got / want - 1.0).abs() < 0.001, "{key}: {got}");
        // Far longer than the sample, and gone within its half second of release.
        assert!((loudness(&out[80000..90000]) / loudness(&out[10000..20000]) - 1.0).abs() < 0.01);
        assert_eq!(loudness(&out[125_000..]), 0.0);
    }
    assert!(bank.find(&[(0, 6)]).is_none());
}

#[test]
fn a_missing_padding_byte_is_forgiven() {
    let odd = chunk(b"ICMT", b"abc");
    for info in [&odd[..], &odd[..odd.len() - 1]] {
        let mut file = sine(&[]);
        file.splice(12..12, info.iter().copied());
        assert!(Bank::new(file).is_ok());
    }
}

#[test]
fn settings_in_the_file_are_followed() {
    let heard = |gens: &[(u16, i16)], velocity: f32| {
        let bank = Bank::new(sine(gens)).unwrap();
        single(&bank, &bank.find(&[(0, 5)]).unwrap(), 69, velocity, 1.0, 1.0, 48000.0)
    };
    let plain = heard(&[], 127.0);
    let db = |x: &[[f32; 2]]| 20.0 * (loudness(&x[24000..]) / loudness(&plain[24000..])).log10();
    // 100 cB, of which players of the format apply two fifths.
    assert!((db(&heard(&[(48, 100)], 127.0)) + 4.0).abs() < 0.1);
    assert!((db(&heard(&[], 64.0)) + 11.9).abs() < 0.5);
    // 20 dB of decay down to the sustained level.
    assert!((db(&heard(&[(36, -12000), (37, 200)], 127.0)) + 20.0).abs() < 0.2);
    assert!((hertz(&heard(&[(51, 12), (52, 50)], 127.0)[4800..], 48000.0) / 907.8 - 1.0).abs() < 0.001);
    let left = heard(&[(17, -500)], 127.0);
    assert!(left.iter().all(|f| f[1].abs() < 1e-4) && left[24000..].iter().any(|f| f[0] > 0.3));
    // A low filter leaves little of the wave.
    assert!(db(&heard(&[(8, 4500)], 127.0)) < -15.0);
}

#[test]
fn damaged_files_are_refused_or_survived() {
    assert!(Bank::new(&b"RIFF"[..]).is_err());
    assert!(Bank::new(vec![0; 5000]).is_err());
    let good = sine(&[(8, 9000), (48, 20)]);
    let mut seed = 1u32;
    for _ in 0..3000 {
        let mut bad = good.clone();
        for _ in 0..3 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            // The wave itself can't do harm.
            let i = (seed >> 8) as usize % (bad.len() - 2100);
            let i = if i < 40 { i } else { i + 2000 };
            bad[i] = (seed >> 3) as u8;
        }
        if let Ok(bank) = Bank::new(bad)
            && let Some(patch) = bank.find(&[(0, 5)])
        {
            let out = single(&bank, &patch, 69, 90.0, 0.05, 0.1, 24000.0);
            assert!(out.iter().flatten().all(|x| x.is_finite()));
        }
    }
    for cut in (0..good.len()).step_by(7) {
        let _ = Bank::new(good[..cut].to_vec());
    }
}

#[test]
fn every_instrument_has_its_own_sound() {
    let ids: Vec<Instrument> = catalog().collect();
    let score = Score::new("", ids, 1, TimeSig::new(4, 4), Key::new(0));
    let has = |b, p| ORCHESTRA.find(&[(b, p)]).is_some();
    for part in &score.parts {
        let i = &part.instrument;
        let p = u16::from(i.program);
        assert!(has(17, p) || has(0, p) || p == 48 || i.is_kit() && has(128, p), "{}", i.id);
    }
    for section in [20, 25, 30, 40, 50] {
        assert!(has(section + 1, 48) && has(section + 1, 44) && has(section, 45));
    }
}

#[test]
fn held_notes_swell_with_a_hairpin() {
    for id in ["horn-f", "violin", "flute"] {
        let mut doc = piece(&[id], "E5", 1);
        dynamic(&mut doc, 0, Dynamic::P);
        let steady = play(&mut player(&doc), 4.0);
        let kind = DirectionKind::Hairpin { words: None, shape: Hairpin::Crescendo, len: Frac::new(1, 1) };
        doc.edit(|t| t.add_direction(StaffId { part: 0, staff: 0 }, 0, Direction::new(Frac::ZERO, kind)));
        let swelling = play(&mut player(&doc), 4.0);
        // Players waver by themselves, so compare moment by moment.
        let louder = |from, to| loudness(&swelling[seconds(from, to)]) / loudness(&steady[seconds(from, to)]);
        assert!((0.9..1.3).contains(&louder(0.2, 0.6)), "{id}: {}", louder(0.2, 0.6));
        assert!(louder(3.3, 3.7) > 1.6, "{id}: {}", louder(3.3, 3.7));
    }
}

#[test]
fn playing_can_start_in_the_middle_of_a_held_note() {
    let doc = piece(&["horn-f", "harp"], "C4", 2);
    let mut p = player(&doc);
    p.seek(2.0);
    p.set_levels(|t| if t == 1 { 1.0 } else { 0.0 });
    p.seek(2.0);
    assert!(loudness(&play(&mut p, 1.0)) < 1e-6, "a harp's note is not plucked again");
    p.set_levels(|_| 1.0);
    p.seek(2.0);
    assert!(loudness(&play(&mut p, 1.0)) > 0.003);
    assert!((p.now() - 3.0).abs() < 0.01);
    p.set_speed(2.0);
    play(&mut p, 1.0);
    assert!((p.now() - 5.0).abs() < 0.01);
    assert!(!p.is_finished());
    play(&mut p, 8.0);
    assert!(p.is_finished());
}

#[test]
fn samples_are_asked_for_in_order_and_only_when_used() {
    let mut doc = piece(&["flute", "trumpet-c"], "C5", 3);
    let all = player(&doc).needs(0.0);
    doc.edit(|t| {
        let at = Loc { staff: StaffId { part: 1, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
        t.enter(at, "1/1".parse().unwrap(), &[]);
    });
    let later = player(&doc).needs(0.0);
    assert_eq!(all.len(), later.len());
    assert!(all.len() <= 6, "{all:?}");
    assert!(all.iter().all(|n| n.at == 0.0));
    assert!(later.iter().any(|n| n.at == 4.0) && later.is_sorted_by(|a, b| a.at <= b.at));
}

#[test]
fn a_tutti_stays_within_bounds() {
    let ids = ["flute", "oboe", "horn-f", "trumpet-c", "trombone", "tuba", "timpani", "violin", "violin", "viola", "cello", "double-bass"];
    let mut doc = piece(&ids, "G4", 1);
    for part in 0..ids.len() {
        dynamic(&mut doc, part, Dynamic::Fff);
    }
    let out = play(&mut player(&doc), 4.0);
    let peak = out.iter().flatten().fold(0.0f32, |a, x| a.max(x.abs()));
    assert!(peak > 0.2 && peak <= 1.0, "{peak}");
    // Nobody jumps from one side of the wave to the other: that would be a click.
    let jump = out.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    assert!(jump < 0.35, "{jump}");
}

#[test]
fn every_drum_makes_a_sound_of_its_own() {
    let mut heard = Vec::new();
    for i in catalog().filter(Instrument::is_kit) {
        for d in &i.kit {
            let mut doc = piece(&[&i.id], &d.at.to_string(), 1);
            dynamic(&mut doc, 0, Dynamic::F);
            let x = play(&mut player(&doc), 0.5);
            assert!(loudness(&x) > 0.005, "{} {}: {}", i.id, d.name, loudness(&x));
            if i.id == "drum-set" {
                heard.push(x);
            }
        }
    }
    for (n, a) in heard.iter().enumerate() {
        assert!(heard[..n].iter().all(|b| a != b), "{n}");
    }
}

#[test]
fn there_is_a_sound_for_every_one_to_choose_from() {
    for program in [0, ORCHESTRAL] {
        let mut heard: Vec<(&str, Vec<[f32; 2]>)> = Vec::new();
        for s in sounds(program) {
            let mut doc = piece(&["snare-drum"], "B4", 1);
            let old = doc.score().parts[0].instrument.clone();
            let mut new = Instrument { program, ..old.clone() };
            new.kit[0].key = s.key;
            assert!(new.free_place(s.at.parse::<Pitch>().unwrap().diatonic(), None).is_some(), "{}", s.name);
            doc.edit(|t| t.set_kit(0, &old, new, &[]));
            dynamic(&mut doc, 0, Dynamic::F);
            let x = play(&mut player(&doc), 0.5);
            assert!(loudness(&x) > 0.003, "{}: {}", s.name, loudness(&x));
            assert!(heard.iter().all(|(name, y)| *name != s.name && *y != x), "{}", s.name);
            heard.push((s.name, x));
        }
    }
}

#[test]
fn drums_ring_on_but_a_hi_hat_shuts() {
    let mut doc = piece(&["drum-set"], "G#5", 1);
    doc.edit(|t| t.set_info(0, |i| i.tempo = Some(Tempo { text: String::new(), quarters: 240.0 })));
    let l = |n| Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(n, 4) };
    let hit = |doc: &mut Document, n, p: &str| {
        let pitches: Vec<Pitch> = p.split_whitespace().map(|p| p.parse().unwrap()).collect();
        doc.edit(|t| t.enter(l(n), Dur::new(Base::Quarter), &pitches));
    };
    (0..4).for_each(|n| hit(&mut doc, n, if n == 0 { "G#5" } else { "" }));
    let after = |doc: &Document| loudness(&play(&mut player(doc), 1.0)[seconds(0.7, 0.9)]);
    let open = after(&doc);
    // The pedal is a quiet sound, but it stops the louder one.
    hit(&mut doc, 1, "D4");
    let shut = after(&doc);
    assert!(open > 0.0005 && shut < open * 0.7, "{open} {shut}");
}

#[test]
fn a_file_without_percussion_leaves_it_silent() {
    let doc = piece(&["snare-drum"], "B4", 1);
    let bank = Arc::new(Bank::new(sine(&[])).unwrap());
    let mut p = Player::new(bank, Arc::new(Performance::new(doc.score())), 48000.0);
    assert_eq!(loudness(&play(&mut p, 1.0)), 0.0);
}

#[test]
fn every_instrument_has_a_sound_of_its_own() {
    let have: Vec<(u16, u16)> = ORCHESTRA.presets().map(|p| (p.0, p.1)).collect();
    for i in catalog() {
        let program = u16::from(i.program);
        let wanted = if i.is_kit() { vec![(128, program)] } else { vec![(17, program), (0, program), (21, program)] };
        assert!(wanted.iter().any(|w| have.contains(w)), "{} has nothing to play it", i.name);
    }
}

#[test]
fn parts_can_be_turned_down_and_brought_in_while_playing() {
    let doc = piece(&["horn-f", "flute"], "C5", 2);
    let mut p = player(&doc);
    p.set_levels(|t| if t == 0 { 1.0 } else { 0.0 });
    p.seek(0.0);
    let wanted = p.needs(0.0);
    let later = wanted.iter().position(|n| n.at.is_infinite()).unwrap();
    assert!(later > 0 && wanted[later..].iter().all(|n| n.at.is_infinite()), "the flute's come last");
    // The same without a change.
    let mut same = player(&doc);
    same.set_levels(|t| if t == 0 { 1.0 } else { 0.0 });
    same.seek(0.0);
    let before = loudness(&play(&mut same, 2.0)[seconds(1.5, 2.0)]);
    play(&mut p, 1.0);
    p.set_levels(|t| if t == 0 { 0.5 } else { 0.0 });
    let change = play(&mut p, 1.0);
    let after = loudness(&change[seconds(0.5, 1.0)]);
    assert!((after / before - 0.5).abs() < 0.1, "{before} to {after}");
    // The flute joins its note that has gone on for two seconds, and the horn goes.
    p.set_levels(|t| t as f32);
    let flute = play(&mut p, 1.0);
    assert!(loudness(&flute[seconds(0.5, 1.0)]) > 0.003);
    p.set_levels(|_| 0.0);
    let end = play(&mut p, 1.5);
    assert!(loudness(&end[seconds(1.0, 1.5)]) < loudness(&flute) / 20.0, "only the room is left");
    // No clicks: nothing jumps by much more than notes themselves do.
    let jump = |x: &[[f32; 2]]| x.windows(2).map(|w| (w[1][0] - w[0][0]).abs()).fold(0.0, f32::max);
    let usual = jump(&change[seconds(0.5, 1.0)]).max(jump(&flute[seconds(0.5, 1.0)]));
    for x in [&change, &flute, &end] {
        assert!(jump(x) < usual * 3.0, "{} against {usual}", jump(x));
    }
}

#[test]
fn mutes_and_the_place_of_the_bow_colour_the_sound() {
    // How loud a note is, and how much of that is above a frequency.
    let heard = |id: &str, pitch: &str, words: &str, above: f32| {
        let mut doc = piece(&[id], pitch, 1);
        dynamic(&mut doc, 0, Dynamic::F);
        if !words.is_empty() {
            doc.edit(|t| t.add_direction(StaffId { part: 0, staff: 0 }, 0, Direction::new(Frac::ZERO, DirectionKind::Technique(words.into()))));
        }
        let x = play(&mut player(&doc), 3.0)[seconds(0.8, 2.8)].to_vec();
        let (mut low, k) = ([0.0f32; 2], (-std::f32::consts::TAU * above / RATE).exp());
        let high: Vec<[f32; 2]> = x.iter().map(|f| std::array::from_fn(|i| { low[i] = f[i] + (low[i] - f[i]) * k; f[i] - low[i] })).collect();
        (loudness(&x), loudness(&high) / loudness(&x))
    };
    let strings = [("violin", "A4", 2000.0), ("viola", "D4", 1500.0), ("cello", "G3", 1000.0), ("double-bass", "G2", 700.0)];
    let brass = [("horn-f", "F3", 700.0), ("trombone", "Bb3", 800.0), ("tuba", "F2", 400.0)];
    // Each with whether it leaves more of what is high, or less.
    let ways = strings.map(|s| (s, vec![("con sord.", false), ("sul tasto", false), ("sul pont.", true)]));
    for ((id, pitch, above), words) in ways.into_iter().chain(brass.map(|b| (b, vec![("con sord.", true)]))) {
        let plain = heard(id, pitch, "", above);
        for (words, brighter) in words {
            let new = heard(id, pitch, words, above);
            let louder = 20.0 * (new.0 / plain.0).log10();
            assert!((-9.5..1.5).contains(&louder), "{id} {words}: {louder} dB");
            assert!(if brighter { new.1 > plain.1 * 1.1 } else { new.1 < plain.1 * 0.93 }, "{id} {words}: {} to {}", plain.1, new.1);
        }
    }
    // Only strings have a bow to move.
    assert_eq!(heard("horn-f", "F3", "", 700.0), heard("horn-f", "F3", "sul pont.", 700.0));
}

#[test]
fn a_measure_is_counted_before_the_music_starts() {
    let doc = piece(&["flute"], "A5", 2);
    let whole = Performance::new(doc.score()).clock.pace(0.0);
    let taps = |x: &[[f32; 2]]| {
        // Moments that are loud after some that were quiet.
        let loud: Vec<bool> = x.chunks(240).map(|c| c.iter().any(|f| f[0].abs() > 0.03)).collect();
        loud.windows(2).filter(|w| !w[0] && w[1]).count() + usize::from(loud[0])
    };
    let mut p = player(&doc);
    p.count_in(0.0);
    let counted = play(&mut p, whole as f32 - 0.1);
    assert_eq!((taps(&counted), p.now()), (4, 0.0));
    assert!(p.is_counting());
    play(&mut p, 1.0);
    assert!(!p.is_counting() && (0.85..0.95).contains(&p.now()), "{}", p.now());

    // The metronome alone, with the flute silent.
    p.set_levels(|_| 0.0);
    p.set_metronome(true);
    p.seek(0.0);
    assert_eq!(taps(&play(&mut p, whole as f32 * 2.0 - 0.1)), 8);
    p.set_metronome(false);
    p.seek(0.0);
    assert_eq!(taps(&play(&mut p, whole as f32)), 0);
}

#[test]
fn a_passage_goes_around_in_time_until_let_go() {
    // Four different notes, four seconds each, of which the second is to be heard again and again.
    let mut doc = piece(&["flute"], "A5", 4);
    let names = ["A4", "C5", "E5", "G5"];
    for (measure, name) in names.iter().enumerate() {
        let at = Loc { staff: StaffId { part: 0, staff: 0 }, measure, voice: 0, at: Frac::ZERO };
        doc.edit(|t| t.enter(at, "1/1".parse().unwrap(), &[name.parse().unwrap()]));
    }
    let mut p = player(&doc);
    // Which of them is heard after some seconds.
    let heard = |p: &mut Player, skip: f32| {
        play(p, skip);
        let x = play(p, 0.5);
        let strength = |hertz: f32| {
            let turn = |i: usize| i as f32 * hertz / RATE * std::f32::consts::TAU;
            let (a, b) = x.iter().enumerate().fold((0.0, 0.0), |(a, b), (i, f)| (a + f[0] * turn(i).cos(), b + f[0] * turn(i).sin()));
            a * a + b * b
        };
        let all = [440.0, 523.25, 659.26, 783.99].map(strength);
        names[(0..4).max_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap()]
    };
    p.set_passage(Some((4.0, 8.0)));
    p.seek(4.0);
    for _ in 0..3 {
        assert_eq!(heard(&mut p, 1.0), "C5");
        play(&mut p, 2.5);
    }
    // Twelve seconds on, it is back where it began, to within a hundredth.
    assert!((p.now() - 4.0).abs() < 0.01 || (p.now() - 8.0).abs() < 0.01, "{}", p.now());
    p.set_passage(None);
    let after = if p.now() < 5.0 { 5.0 } else { 1.0 };
    assert_eq!(heard(&mut p, after), "E5");

    // With the end of the piece in it, it never finishes. Told so late, it goes back at once.
    p.set_passage(Some((12.0, 16.0)));
    p.seek(12.0);
    play(&mut p, 9.0);
    assert!(!p.is_finished() && (12.9..13.1).contains(&p.now()), "{}", p.now());
    p.set_passage(Some((0.0, 4.0)));
    assert_eq!(heard(&mut p, 1.0), "A4");
    p.set_passage(None);
    play(&mut p, 25.0);
    assert!(p.is_finished());
}
