//! Repeats, endings and jumps: what gets played when, and that editing keeps them in place.

use score::*;

/// A score with one measure for each word. In a word, `|:` starts a repeat and `:|` ends one,
/// with a number for more than two times; `[1,2` is an ending; `S` and `O` are the segno and the
/// coda, `>O` is "to coda", `F` is Fine, and `DC`, `DS` jump, with `F` or `O` to say until where.
fn score(text: &str) -> Score {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut s = Score::new("", vec![instrument("flute").unwrap()], words.len(), TimeSig::new(4, 4), Key::new(0));
    for (m, w) in s.measures.iter_mut().zip(words) {
        for sign in w.split('.') {
            match sign {
                "-" => {}
                "|:" => m.repeat_start = true,
                "S" => m.segno = true,
                "O" => m.coda = true,
                ">O" => m.to_coda = true,
                "F" => m.fine = true,
                x if x.starts_with(":|") => m.repeat_end = Some(x[2..].parse().unwrap_or(2)),
                x if x.starts_with('[') => m.ending = x[1..].split(',').map(|n| n.parse().unwrap()).collect(),
                x if x.starts_with('D') => {
                    let to = if x.starts_with("DC") { Target::Start } else { Target::Segno };
                    let until = match &x[2..] {
                        "F" => Until::Fine,
                        "O" => Until::Coda,
                        _ => Until::End,
                    };
                    m.jump = Some(Jump { to, until });
                }
                x => panic!("{x}"),
            }
        }
    }
    s.check().unwrap();
    s
}
/// The measures played, counting from one.
fn order(text: &str) -> Vec<usize> {
    score(text).playing_order().iter().map(|m| m + 1).collect()
}

#[test]
fn repeats_go_back_to_their_start() {
    assert_eq!(order("- - -"), [1, 2, 3]);
    assert_eq!(order("- :| -"), [1, 2, 1, 2, 3]);
    assert_eq!(order("- |: :| -"), [1, 2, 3, 2, 3, 4]);
    assert_eq!(order("|:.:|3 -"), [1, 1, 1, 2]);
    // A repeat with no start goes back to the end of the one before.
    assert_eq!(order("- :| - :| -"), [1, 2, 1, 2, 3, 4, 3, 4, 5]);
}

#[test]
fn endings_are_played_in_turn() {
    assert_eq!(order("|: - [1.:| [2 -"), [1, 2, 3, 1, 2, 4, 5]);
    assert_eq!(order("|: [1 [1.:| [2 [2 -"), [1, 2, 3, 1, 4, 5, 6]);
    assert_eq!(order("|: [1,2.:| [3 -"), [1, 2, 1, 2, 1, 3, 4]);
    assert_eq!(order("|: [1.:| [2.:| [3 -"), [1, 2, 1, 3, 1, 4, 5]);
    // A second ending with no bracket over the first.
    assert_eq!(order("- - :| [2 -"), [1, 2, 3, 1, 2, 3, 4, 5]);
    // The next repeat starts after the last ending, marked or not.
    assert_eq!(order("- [1.:| [2 - :| -"), [1, 2, 1, 3, 4, 5, 4, 5, 6]);
    assert_eq!(order("- [1.:| [2 |: [1.:| [2"), [1, 2, 1, 3, 4, 5, 4, 6]);
    // A last ending with a repeat sign of its own, and a first without.
    assert_eq!(order("|: [1.:| [2.:| -"), [1, 2, 1, 3, 4]);
    assert_eq!(order("|: [1 [2 -"), [1, 2, 3, 4]);
}

#[test]
fn jumps_are_made_once_without_repeats() {
    assert_eq!(order("- DC"), [1, 2, 1, 2]);
    // A minuet and trio.
    assert_eq!(order(":| |: :|.F |: :|.DCF"), [1, 1, 2, 3, 2, 3, 4, 5, 4, 5, 1, 2, 3]);
    assert_eq!(order("- S - DS"), [1, 2, 3, 4, 2, 3, 4]);
    assert_eq!(order("- S >O - DSO O -"), [1, 2, 3, 4, 5, 2, 3, 6, 7]);
    assert_eq!(order("- [1.:| [2.F - DCF"), [1, 2, 1, 3, 4, 5, 1, 3]);
    // Signs that are missing are done without.
    assert_eq!(order("- - DSF -"), [1, 2, 3, 1, 2, 3, 4]);
    assert_eq!(order("- >O - DCO"), [1, 2, 3, 4, 1, 2]);
}

#[test]
fn signs_survive_saving_and_nonsense_is_refused() {
    let s = score("S |:.O [1.:|3 [2.>O F.DSO");
    assert_eq!(from_json(&to_json(&s)).unwrap(), s);
    assert!(!to_json(&score("- -")).contains("repeat"), "nothing is said about what isn't there");
    let mut bad = s.clone();
    bad.measures[0].repeat_end = Some(1);
    assert!(bad.check().is_err());
    let mut bad = s;
    bad.measures[0].ending = vec![2, 1];
    assert!(bad.check().is_err());
}

fn signs(s: &Score) -> Vec<String> {
    s.measures
        .iter()
        .map(|m| {
            let mut out = String::new();
            out += if m.repeat_start { "|:" } else { "" };
            out += &m.ending.iter().map(|n| n.to_string()).collect::<String>();
            out += if m.fine { "F" } else { "" };
            out += if m.repeat_end.is_some() { ":|" } else { "" };
            out
        })
        .collect()
}

#[test]
fn measures_and_time_signatures_can_change_around_them() {
    let mut doc = Document::new(score("- |: - [1 [1.:| [2.F"));
    doc.edit(|t| t.insert_measures(4, 1));
    doc.edit(|t| t.insert_measures(3, 1));
    assert_eq!(signs(doc.score()), ["", "|:", "", "", "1", "1", "1:|", "2F"]);
    doc.undo();
    doc.undo();
    // Twice as many measures, each half as long.
    doc.edit(|t| assert!(t.set_time(0, TimeSig::new(2, 4))));
    assert_eq!(signs(doc.score()), ["", "", "|:", "", "", "", "1", "1", "1", "1:|", "2", "2F"]);
    doc.undo();
    assert_eq!(signs(doc.score()), ["", "|:", "", "1", "1:|", "2F"]);
}

#[test]
fn a_repeat_with_endings_takes_two_steps() {
    let mut doc = Document::new(score("- - - - -"));
    doc.edit(|t| t.repeat(1..4));
    assert_eq!(signs(doc.score()), ["", "|:", "", ":|", ""]);
    doc.edit(|t| t.set_ending(3..4, &[1]));
    doc.edit(|t| t.set_ending(4..5, &[2]));
    assert_eq!(signs(doc.score()), ["", "|:", "", "1:|", "2"]);
    assert_eq!(doc.score().playing_order(), [0, 1, 2, 3, 1, 2, 4]);
    // Without the repeat signs first, they still go back.
    let mut doc = Document::new(score("- - -"));
    doc.edit(|t| t.set_ending(1..2, &[1]));
    doc.edit(|t| t.set_ending(2..3, &[2]));
    assert_eq!(doc.score().playing_order(), [0, 1, 0, 2]);
    doc.edit(|t| t.set_ending(1..3, &[]));
    assert_eq!(signs(doc.score()), ["", ":|", ""]);
}
