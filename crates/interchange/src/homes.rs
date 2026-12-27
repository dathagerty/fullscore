//! Which staff each voice of a file belongs to, where its notes are on more than one.

use crate::read::{child, number, text};
use roxmltree::Node;
use std::collections::{BTreeMap, HashMap, HashSet};

/// The home staff of voices in a measure.
pub type Homes = HashMap<(usize, String), usize>;

/// Voices a file has on two staves at once are two voices of the same name.
#[derive(Default)]
struct Voice {
    /// Notes on each staff.
    count: BTreeMap<usize, usize>,
    /// Notes on each staff in each measure.
    bars: BTreeMap<usize, BTreeMap<usize, usize>>,
    /// Said outright, by measure.
    told: HashMap<usize, usize>,
}

fn staff(n: Node) -> usize {
    number(n, "staff").map_or(0, |s| (s as usize).max(1) - 1)
}

/// Whether a chord has notes on two staves, which then are no longer one chord.
pub fn is_split(n: Node) -> bool {
    let note = |n: &Node| n.is_element();
    let follows = |n: &Node| n.has_tag_name("note") && child(*n, "chord").is_some();
    let mut first = n;
    while follows(&first) {
        match first.prev_siblings().skip(1).find(note).filter(|p| p.has_tag_name("note")) {
            Some(p) => first = p,
            None => break,
        }
    }
    let rest = first.next_siblings().skip(1).filter(note).take_while(follows);
    rest.into_iter().any(|o| staff(o) != staff(first))
}

/// Finds where the voices of a part belong, but only those that go from one staff to another.
pub fn homes(measures: &[Node], staves: usize) -> Homes {
    let mut voices: HashMap<String, Voice> = HashMap::new();
    let mut double: HashSet<String> = HashSet::new();
    if staves < 2 {
        return Homes::new();
    }
    for (m, measure) in measures.iter().enumerate() {
        let mut at = 0.0;
        let mut spans: HashMap<String, Vec<(f64, f64, usize)>> = HashMap::new();
        for n in measure.children() {
            let len = number(n, "duration").unwrap_or(0.0);
            match n.tag_name().name() {
                "backup" => at -= len,
                "forward" => at += len,
                "note" if child(n, "chord").is_none() && child(n, "grace").is_none() && child(n, "cue").is_none() => {
                    let name = text(n, "voice").unwrap_or_else(|| "1".into());
                    let on = staff(n);
                    let mine = spans.entry(name.clone()).or_default();
                    if mine.iter().any(|(a, b, s)| *s != on && *a < at + len && at < *b) {
                        double.insert(name.clone());
                    }
                    mine.push((at, at + len, on));
                    let v = voices.entry(name).or_default();
                    if child(n, "rest").is_none() && !is_split(n) {
                        *v.count.entry(on).or_default() += 1;
                        *v.bars.entry(m).or_default().entry(on).or_default() += 1;
                    }
                    if let Some(home) = n.attribute("home").and_then(|h| h.parse::<usize>().ok()) {
                        v.told.insert(m, home.clamp(1, staves) - 1);
                    }
                    at += len;
                }
                _ => {}
            }
        }
    }
    let most = |count: &BTreeMap<usize, usize>| count.iter().max_by_key(|(s, n)| (**n, std::cmp::Reverse(**s))).map(|p| *p.0);
    let mut out = Homes::new();
    for (name, v) in voices.into_iter().filter(|(name, _)| !double.contains(name)) {
        let Some(usual) = most(&v.count) else { continue };
        // Most programs count four voices to a staff.
        let counted = name.parse::<usize>().is_ok_and(|n| n > 0 && (n - 1) / 4 == usual);
        for (m, bar) in v.bars {
            let here = if bar.contains_key(&usual) || counted { Some(usual) } else { most(&bar) };
            let home = v.told.get(&m).copied().or(here);
            if let Some(home) = home.filter(|h| bar.keys().any(|s| s != h)) {
                out.insert((m, name.clone()), home);
            }
        }
    }
    out
}
