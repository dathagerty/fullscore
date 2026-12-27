//! A short original piece for full orchestra, to open on and to test with.

use crate::*;

/// Music by part index and starting measure. Notes read `pitch[+pitch]:value`, where values are
/// w h q e s, dotted with `.`, in triplets with `3`, then marks: `~` tie, `(` `)` slur, and
/// words after `!`, where `tr` and a digit is a
/// tremolo, `tl` a trill with a line, and `ar` a spread chord. Two pitches or chords joined by `_` alternate. Grace notes stand first, as `C5,D5/`:
/// one alone is an eighth with a stroke, several are sixteenths. Pitches are sounding.
const MUSIC: &[(usize, usize, usize, &str)] = &[
    // Piccolo and flutes
    (0, 0, 4, "D6:q.!f E6:e F#6:q A6:q | B6:q A6:q G6:h | r:q E6:q3 F#6:q3 G6:q3 A6:q | D6,E6/F#6:w"),
    (1, 0, 0, "A5:h!f( D6:q F#6:q) | F#6:h D6:q A5:q | B5:q.( D6:e) G6:q D6:q | C#6:h. r:q | F#6:q.!ff E6:e D6:q B5:q | D6:q G6:q B6:h!tl | A6:e( G6:e F#6:e E6:e) D6:q C#6:q | D6:w"),
    (2, 0, 0, "F#5:h!f( A5:h) | A5:h F#5:h | G5:h B5:h | A5:h. r:q | D6:h!ff B5:h | B5:h D6:h | E5:h A5:q G5:q | F#5:w"),
    // Oboes
    (3, 0, 0, "D5:q!f!st D5:q!st D5:q!st D5:q!st | F#5:h D5:h | G5:h.!ac D5:q | E5:h. r:q | B5:h!ff F#5:h | G5:h. B5:q | A5:h A5:q G5:q | F#5:w"),
    (3, 0, 8, "C5:q!p( F5:q Bb5/A5:q) | G5:h( Bb5:q) | A5:e3( G5:e3 F5:e3 E5:q G5:q) | F5:h.!fe"),
    (4, 0, 0, "A4:q!f!st A4:q!st A4:q!st A4:q!st | A4:w | B4:w | C#5:h. r:q | F#5:h!ff D5:h | D5:w | C#5:h E5:h | D5:w"),
    // Clarinets
    (5, 0, 0, "F#4:q!f!st F#4:q!st F#4:q!st F#4:q!st | D5:w | D5:h G4:h | A4:h. r:q | D5:h!ff B4:h | B4:w | G4:h C#5:h | A4:w"),
    (5, 0, 8, "A4:h.!pp | Bb4:h. | C5:q( Bb4:h) | A4:h.!fe"),
    (6, 0, 0, "D4:q!f!st D4:q!st D4:q!st D4:q!st | F#4:w | G4:w | E4:h. r:q | B3:h!ff D4:h | G4:w | E4:w | F#4:w"),
    (6, 0, 8, "F4:h.!pp | G4:h. | G4:q( E4:h) | F4:h.!fe"),
    // Bassoons
    (7, 0, 0, "D3:h!f A3:h | F#3:w | G3:h D3:h | A3:h. r:q | B3:h!ff F#3:h | G3:w | A3:h A2:h | D3:w"),
    (7, 0, 8, "F3:h.!pp | E3:h. | C3:h.~ | C3:h.!fe"),
    (8, 0, 0, "D3:h!f D3:h | F#2:w | G2:w | A2:h. r:q | B2:w!ff | G2:w | A2:w | D3:w"),
    // Horns
    (9, 0, 0, "D4+F#4:w!f | D4+A4:w | D4+G4:w | C#4+A4:h.!te A4:q!ac | D4+F#4:h.!ff F#4:q!ac | D4+G4:w | C#4+G4:w | D4+F#4:w"),
    (10, 0, 0, "A3+D4:w!f | A3+D4:w | B3+D4:w | E3+A3:h. A3:q!ac | B3+D4:w!ff | B3+D4:w | A3+E4:w | A3+D4:w"),
    // Brass
    (11, 0, 0, "D5:q.!f D5:s D5:s D5:h | r:w | D5:q. D5:s D5:s D5:h | E5:h. r:q | F#5:q.!ff!ma F#5:s F#5:s F#5:h!ma | G5:h. G5:q | E5:h E5:h | F#5:w"),
    (12, 0, 0, "A4:q.!f A4:s A4:s A4:h | r:w | B4:q. B4:s B4:s B4:h | A4:h. r:q | D5:q.!ff!ma D5:s D5:s D5:h!ma | D5:h. D5:q | C#5:h C#5:h | D5:w"),
    (13, 0, 0, "D3+A3:w!f | D3+A3:w | D3+B3:w | E3+A3:h. r:q | F#3+B3:w!ff | G3+B3:w | E3+A3:w | F#3+A3:w"),
    (14, 0, 0, "D3:w!f | F#2:w | G2:w | A2:h. r:q | B2:w!ff | G2:w | A2:w | D3:w"),
    (15, 0, 0, "D2:w!f | F#2:w | G2:w | A2:h. r:q | B1:w!ff | G1:w | A1:w | D2:w"),
    // Timpani
    (16, 0, 0, "D3:q!f D3:e D3:e D3:q D3:q | D3:q r:h. | r:w | A2:e!mf A2:e A2:e A2:e A2:s A2:s A2:s A2:s A2:q | D3:q!ff r:h. | r:w | A2:q A2:q A2:s A2:s A2:s A2:s A2:q | D3:w!tr3"),
    // Percussion: bass drum F4, snare drum C5, clash cymbals F5, suspended cymbal G5, triangle A5
    (17, 0, 0, "F4+F5:q!f r:q r:h | r:w | F4:q r:q r:h | r:h C5:h!mf!tr3 | F4+F5:q!ff r:q r:h | r:w | F4:q r:q C5:s C5:s C5:s C5:s C5:q | F4+G5:w!ff!tr3"),
    (17, 0, 8, "A5:h.!pp | r:h. | A5:h."),
    // Harp
    (18, 0, 8, "F4:e!p A4:e C5:e F5:e A5:e C6:e | G4:e Bb4:e C5:e E5:e G5:e Bb5:e | A4:e C5:e F5:e G4:e Bb4:e E5:e | F4+A4+C5+F5:h.!ar"),
    (18, 1, 8, "F2:h. | C3:h. | C2:h. | F2+C3:h.!ar"),
    // Strings
    (19, 0, 0, "D5:q.!f( E5:e) F#5:q A5:q | A5:h( F#5:q D5:q) | B5:q.( A5:e) G5:q B5:q | A5:h.~ A5:e E5:e | D6:q.!ff( C#6:e) B5:q F#5:q | G5:q B5:q D6:h | C#6:e( B5:e A5:e G5:e) F#5:q E5:q | D5:w"),
    (19, 0, 8, "r:h. | r:h. | r:h. | C6:h.!pp!fe"),
    (20, 0, 0, "F#4:e!f A4:e F#4:e A4:e D5:e A4:e F#4:e A4:e | F#4:e A4:e D5:e A4:e F#4:e A4:e D5:e A4:e | G4:e B4:e D5:e B4:e G4:e B4:e D5:e B4:e | A4:s B4:s C#5:s D5:s E5:e C#5:e A4:h | B4+D5:h!ff!tr3 F#4+D5:h!tr3 | B4_D5:w!tr3 | E4_G4:h!tr3 C#5_E5:h!tr3 | A3+F#4:w"),
    (20, 0, 8, "r:h. | r:h. | r:h. | A4:h.!pp!fe"),
    (21, 0, 0, "D4:e.!f!ac A3:s D4:e.!ac A3:s D4:h | D4:q A3:q D4:h | D4:h B3:h | C#4:e. A3:s C#4:e. E4:s A4:h | F#4:w!ff | G4:h D4:h | C#4:h G3:h | F#3+D4:w"),
    (21, 0, 8, "C4:h.!pp | C4:h. | Bb3:h. | A3:h.!fe"),
    (22, 0, 0, "D3:q!f F#3:q A3:q D4:q | F#3:q A3:q D4:q F#3:q | G3:q B3:q D4:q G3:q | A3:q G3:e F#3:e E3:e D3:e C#3:e A2:e | B2:q!ff D3:q F#3:q B3:q | G3:q D3:q B2:q G2:q | A2:h A3:h | D3:w"),
    (22, 0, 8, "F3:q!pp C3:q F2:q | E3:q C3:q C2:q | C3:h. | F2:h.!fe"),
    (23, 0, 0, "D2:h!f D2:h | F#2:h F#2:h | G2:h G2:h | A2:h. A2:q | B1:h!ff B1:h | G1:h G1:h | A1:h A1:h | D2:w"),
    (23, 0, 8, "F1:h.!pp | C2:h. | C2:h. | F1:h.!fe"),
];

/// Marks by part index and measure: offset in quarters, then what. `<n` and `>n` are hairpins n
/// quarters long, `/` starts expression, and the rest is technique.
const MARKS: &[(usize, usize, i64, &str)] = &[
    (1, 3, 0, "<4"),
    (2, 3, 0, "<4"),
    (3, 3, 0, "<4"),
    (3, 8, 0, "/dolce"),
    (3, 9, 1, ">5"),
    (4, 3, 0, "<4"),
    (5, 3, 0, "<4"),
    (6, 3, 0, "<4"),
    (7, 3, 0, "<4"),
    (8, 3, 0, "<4"),
    (13, 3, 0, "<3"),
    (15, 3, 0, "<3"),
    (16, 3, 0, "<4"),
    (17, 3, 2, "<2"),
    (19, 3, 0, "<4"),
    (19, 10, 0, "con sord."),
    (20, 3, 2, "<2"),
    (20, 10, 0, "con sord."),
    (21, 3, 0, "<4"),
    (21, 5, 0, "div."),
    (21, 6, 0, "unis."),
    (22, 3, 0, "<4"),
    (22, 8, 0, "pizz."),
    (22, 10, 0, "arco"),
    (22, 10, 0, ">3"),
    (23, 3, 0, "<4"),
];

/// The demonstration score.
pub fn demo() -> Score {
    let common = TimeSig::new(4, 4);
    let mut s = Score::new("Overture for a Winter Morning", orchestra(), 12, common, Key::new(2));
    s.header.subtitle = "Demonstration score".into();
    for m in &mut s.measures[8..] {
        m.time = TimeSig::new(3, 4);
        m.key = Key::new(-1);
    }
    s.measures[7].barline = Barline::Double;
    s.measures[0].tempo = Some(Tempo { text: "Maestoso".into(), quarters: 92.0 });
    s.measures[8].tempo = Some(Tempo { text: "Tranquillo".into(), quarters: 66.0 });
    let rit = Gradual { text: "poco rit.".into(), faster: false, len: Frac::new(2, 1), to: None };
    s.measures[6].set_pace(Frac::ZERO, Pace::Gradual(rit));
    s.measures[4].rehearsal = Some("A".into());
    for &(part, staff, from, text) in MUSIC {
        for (i, bar) in text.split('|').enumerate() {
            let events: Vec<Event> = bar.split_whitespace().map(token).collect();
            if events.iter().any(|e| !e.is_rest()) {
                s.parts[part].staves[staff].measures[from + i].voices[0] = events;
            }
        }
    }
    for &(part, measure, quarters, what) in MARKS {
        let hairpin = |shape, n: &str| {
            let len = Frac::new(n.parse().expect("a count of quarters"), 4);
            DirectionKind::Hairpin { words: None, shape, len }
        };
        let kind = match what.split_at(1) {
            ("<", n) => hairpin(Hairpin::Crescendo, n),
            (">", n) => hairpin(Hairpin::Diminuendo, n),
            ("/", text) => DirectionKind::Expression(text.into()),
            _ => DirectionKind::Technique(what.into()),
        };
        let m = &mut s.parts[part].staves[0].measures[measure];
        m.directions.push(Direction::new(Frac::new(quarters, 4), kind));
    }
    // The violas divide for a measure.
    s.parts[21].staves[0].measures[5].voices =
        ["G4:h D4:h", "B3:q D4:q B3:q G3:q", "", ""].map(|t| t.split_whitespace().map(token).collect());
    s
}

fn token(t: &str) -> Event {
    let mut words = t.split('!');
    let body = words.next().unwrap_or_default();
    let marks: Vec<&str> = words.collect();
    let all = t;
    let (graces, body) = body.split_once('/').unwrap_or(("", body));
    let (pitches, value) = body.split_once(':').expect("pitch:value");
    let base = match value.as_bytes()[0] {
        b'w' => Base::Whole,
        b'h' => Base::Half,
        b'q' => Base::Quarter,
        b'e' => Base::Eighth,
        _ => Base::N16,
    };
    let dur = Dur {
        base,
        dots: value.matches('.').count() as u8,
        tuplet: value.contains('3').then_some(Tuplet::TRIPLET),
    };
    let mut e = Event::rest(dur);
    if pitches != "r" {
        let note = |p: &str| Note { pitch: p.parse().expect("a pitch"), tie: all.contains('~'), ..Note::new(p.parse().expect("a pitch")) };
        let mut sides = pitches.split('_').map(|side| side.split('+').map(note).collect());
        e = Event::chord(dur, sides.next().unwrap_or_default());
        e.alternate = sides.next().unwrap_or_default();
    }
    let graces: Vec<&str> = graces.split(',').filter(|g| !g.is_empty()).collect();
    e.before.slash = graces.len() == 1;
    let dur = Dur::new(if graces.len() == 1 { Base::Eighth } else { Base::N16 });
    e.before.notes = graces.iter().map(|g| Grace::new(dur, [g.parse().expect("a pitch")])).collect();
    e.slur_start = all.contains('(');
    e.slur_end = all.contains(')');
    for m in marks {
        match m.trim_end_matches(['(', ')', '~']) {
            "st" => e.artics.push(Articulation::Staccato),
            "ac" => e.artics.push(Articulation::Accent),
            "te" => e.artics.push(Articulation::Tenuto),
            "ma" => e.artics.push(Articulation::Marcato),
            "fe" => e.artics.push(Articulation::Fermata),
            "tl" => e.ornament = Some(Ornament { line: true, ..Ornament::new(OrnamentKind::Trill) }),
            "ar" => e.arpeggio = Some(Arpeggio::Up),
            t if t.starts_with("tr") => e.tremolo = t[2..].parse().expect("a count of strokes"),
            d => e.dynamic = Dynamic::ALL.into_iter().find(|x| x.name() == d),
        }
    }
    e
}
