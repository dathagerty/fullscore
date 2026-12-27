//! What MIDI files say beyond notes: words, and how hard each note is struck.

use score::*;

/// A syllable, and when it is sung in whole notes from the start.
#[derive(Clone, PartialEq, Debug)]
pub struct Sung {
    pub at: f64,
    pub text: String,
    pub follow: Follow,
}

/// Longer than this isn't one syllable.
const LONG: usize = 40;

/// Tells syllables from the words they are in. Some programs end those inside a word with a hyphen,
/// others end each word with a space, or begin it with one or, for a new line, with a slash.
pub fn syllables(said: &[(f64, String)]) -> Vec<Sung> {
    let gap = |c: char| c.is_whitespace() || c == '/' || c == '\\';
    let joint = |s: &str| s.trim_matches(gap).ends_with('-');
    let hyphens = said.iter().any(|s| joint(&s.1));
    let gaps = said.iter().any(|s| s.1.starts_with(gap) || s.1.ends_with(gap));
    let mut out: Vec<Sung> = Vec::new();
    // Whether there was a gap since the last.
    let mut parted = true;
    for (at, s) in said {
        let text = s.trim_matches(gap).trim_end_matches(['-', '_']).trim_start_matches('-');
        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().filter(|c| !c.is_control()).collect();
        parted |= s.starts_with(gap);
        if text.is_empty() {
            // A line or a hyphen by itself, for a note that goes on.
            parted |= s.ends_with(gap);
            continue;
        }
        if let Some(last) = out.last_mut()
            && gaps && !hyphens && !parted
        {
            last.follow = Follow::Hyphen;
        }
        parted = s.ends_with(gap);
        out.push(Sung { at: *at, text, follow: if joint(s) { Follow::Hyphen } else { Follow::Space } });
    }
    if let Some(last) = out.last_mut() {
        last.follow = Follow::Space;
    }
    out.retain(|s| s.text.chars().count() <= LONG);
    out
}

/// How well words go with notes, from 0 to 1: notes begin with syllables, and few are without.
pub fn fit(sung: &[Sung], downs: &[f64]) -> f64 {
    let near = |at: f64| {
        let i = downs.partition_point(|d| *d < at - 0.015);
        downs.get(i).is_some_and(|d| *d < at + 0.015)
    };
    // Notes of a chord count once.
    let notes = 1 + downs.windows(2).filter(|d| d[1] - d[0] > 0.015).count();
    2.0 * sung.iter().filter(|s| near(s.at)).count() as f64 / (sung.len() + notes) as f64
}

/// Loudness from a moment on, in whole notes from the start.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Turn {
    pub at: f64,
    pub to: Dynamic,
    /// When it began to get louder or softer, if that was bit by bit.
    pub from: Option<(f64, Hairpin)>,
}

const USUAL: [Dynamic; 8] = [Dynamic::Ppp, Dynamic::Pp, Dynamic::P, Dynamic::Mp, Dynamic::Mf, Dynamic::F, Dynamic::Ff, Dynamic::Fff];

/// Less than this between the softest and the loudest says nothing.
const FLAT: f32 = 12.0;

/// Notes struck together count as one, as loud as they are on the whole.
fn together(struck: &[(f64, f32)]) -> Vec<(f64, f32)> {
    let mut all = struck.to_vec();
    all.sort_by(|a, b| a.0.total_cmp(&b.0));
    let chords = all.chunk_by(|a, b| b.0 - a.0 < 0.01);
    chords.map(|c| (c[0].0, c.iter().map(|n| n.1).sum::<f32>() / c.len() as f32)).collect()
}

/// Whether notes are struck as if somebody meant something by it.
pub fn varies(struck: &[(f64, f32)]) -> bool {
    let mut all: Vec<f32> = together(struck).into_iter().map(|n| n.1).collect();
    all.sort_by(f32::total_cmp);
    let part = |of: usize| all.get(all.len() * of / 20).copied().unwrap_or_default();
    part(19) - part(1) > FLAT
}

/// The dynamics that say how loud notes are, given when and how hard they were struck. An accent
/// isn't one, nor are the ups and downs of a phrase: they are only where the music goes on at
/// another loudness.
pub fn dynamics(struck: &[(f64, f32)]) -> Vec<Turn> {
    let notes = together(struck);
    let Some(last) = notes.last() else { return vec![] };
    let mut near = 10.0;
    loop {
        let out = turns(&notes, near);
        // Somebody who plays freely never stays at one, so it takes more to be a change.
        if out.len() as f64 <= 2.0 + last.0 / 1.5 || near > 40.0 {
            return out;
        }
        near *= 1.4;
    }
}

fn turns(notes: &[(f64, f32)], near: f32) -> Vec<Turn> {
    // What it is on the whole from a note on, for a measure or so.
    let ahead = |i: usize| {
        let end = notes.partition_point(|n| n.0 < notes[i].0 + 1.0 - 1e-6).max(i + 4).min(notes.len());
        let mut some: Vec<f32> = notes[i..end].iter().map(|n| n.1).collect();
        some.sort_by(f32::total_cmp);
        some[some.len() / 2]
    };
    let nearest = |l: f32| {
        let apart = |d: &Dynamic| (perform::loudness(*d) - l).abs();
        USUAL.into_iter().min_by(|a, b| apart(a).total_cmp(&apart(b))).unwrap_or(Dynamic::Mf)
    };
    let mut now = ahead(0);
    // Each with the time of the note before.
    let mut out = vec![(notes[0].0, Turn { at: notes[0].0, to: nearest(now), from: None })];
    for i in 1..notes.len() {
        let next = ahead(i);
        let there = next - now;
        let to = nearest(next);
        // An accent shortly before isn't where it changes.
        let begun = notes[i..].iter().take(2).all(|n| (n.1 - now) * there.signum() >= near * 0.8);
        if !begun || there.abs() < near || out.last().is_some_and(|t| t.1.to == to) {
            continue;
        }
        out.push((notes[i - 1].0, Turn { at: notes[i].0, to, from: None }));
        now = next;
    }
    // Several steps the same way in a row are one long one, and one by itself is sudden.
    let mut joined: Vec<Turn> = Vec::new();
    let mut i = 0;
    while i < out.len() {
        let louder = |k: usize| perform::loudness(out[k].1.to) > perform::loudness(out[k - 1].1.to);
        let mut j = i;
        while i > 0 && j + 1 < out.len() && louder(j + 1) == louder(i) && out[j + 1].1.at - out[j].1.at <= 1.0 + 1e-6 {
            j += 1;
        }
        let from = (j > i).then(|| (out[i].0, if louder(i) { Hairpin::Crescendo } else { Hairpin::Diminuendo }));
        joined.push(Turn { from, ..out[j].1 });
        i = j + 1;
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(said: &[&str]) -> String {
        let said: Vec<(f64, String)> = said.iter().enumerate().map(|(i, s)| (i as f64, s.to_string())).collect();
        syllables(&said).iter().map(|s| format!("{}{}", s.text, if s.follow == Follow::Hyphen { "-" } else { " " })).collect::<String>().trim().into()
    }

    #[test]
    fn syllables_are_joined_however_a_program_says_so() {
        assert_eq!(words(&["Glo-", "ri-", "a ", "in ", "ex-", "cel-", "sis "]), "Glo-ri-a in ex-cel-sis");
        assert_eq!(words(&["Glo-", "ri-", "a", "in", "ex-", "cel-", "sis"]), "Glo-ri-a in ex-cel-sis");
        assert_eq!(words(&["Glo", "ri", "a ", "in ", "ex", "cel", "sis\r"]), "Glo-ri-a in ex-cel-sis");
        assert_eq!(words(&["\\Glo", "ri", "a", " in", "/ex", "cel", "sis"]), "Glo-ri-a in ex-cel-sis");
        assert_eq!(words(&["Glo", "ri", "a", "in"]), "Glo ri a in");
        assert_eq!(words(&["A-", "_", "men", "-", "_"]), "A-men");
    }
}
