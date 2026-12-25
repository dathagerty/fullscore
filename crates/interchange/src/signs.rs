//! Finds out from MusicXML where playing goes next: endings, segno, coda, Fine, D.C. and D.S.
//! Files say these things in signs, in words, in instructions for playback, or in any mixture.

use crate::read::child;
use roxmltree::Node;
use score::*;
use std::collections::BTreeSet;

#[derive(Default)]
pub struct Signs {
    /// An ending that has begun in the part being read, and its numbers.
    open: Option<(usize, Vec<u8>)>,
    /// Coda signs with nothing to say which end of the jump they are, and whether each is at the
    /// start of its measure.
    codas: BTreeSet<(usize, bool)>,
    /// Jumps that don't say how far to play.
    vague: BTreeSet<usize>,
    /// Jumps known from words, which may have been written early to make them fit.
    worded: BTreeSet<usize>,
}

impl Signs {
    /// Returns whether it could be understood in full.
    pub fn ending(&mut self, n: Node, left: bool, m: usize, score: &mut Score) -> bool {
        if n.attribute("type") == Some("start") {
            if let Some((from, times)) = self.open.take() {
                bracket(score, from, m.saturating_sub(1), &times);
            }
            let read = |t: &str| -> Vec<u8> {
                let numbers = t.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok());
                let mut times: Vec<u8> = numbers.filter(|n| (1..=MOST_TIMES).contains(n)).collect();
                times.sort();
                times.dedup();
                times
            };
            let mut times = read(n.attribute("number").unwrap_or_default());
            if times.is_empty() {
                times = read(n.text().unwrap_or_default());
            }
            let fine = !times.is_empty();
            self.open = fine.then_some((m + usize::from(!left), times));
            return fine;
        }
        if let Some((from, times)) = self.open.take() {
            bracket(score, from, if left { m.saturating_sub(1) } else { m }, &times);
        } else if !left && child(n.parent().unwrap_or(n), "repeat").is_some() && score.measures[m].ending.is_empty() {
            // One that never began: a first ending, of a measure at least.
            score.measures[m].ending = vec![1];
            return false;
        }
        true
    }

    /// An ending left open goes no further than its first measure.
    pub fn end_part(&mut self, score: &mut Score) {
        if let Some((from, times)) = self.open.take() {
            bracket(score, from, from, &times);
        }
    }

    pub fn segno(&mut self, at: Frac, m: usize, score: &mut Score) {
        let here = starting(at, m, score);
        score.measures[here].segno = true;
    }

    /// Playback instructions.
    pub fn sound(&mut self, n: Node, at: Frac, m: usize, score: &mut Score) {
        let says = |a: &str| n.attribute(a).is_some_and(|v| v != "no" && !v.is_empty());
        if says("segno") {
            self.segno(at, m, score);
        }
        if says("coda") {
            let here = starting(at, m, score);
            score.measures[here].coda = true;
        }
        score.measures[m].to_coda |= says("tocoda");
        score.measures[m].fine |= says("fine");
        let to = if says("dacapo") { Some(Target::Start) } else { says("dalsegno").then_some(Target::Segno) };
        if let Some(to) = to {
            self.jump(to, None, m, score);
        }
    }

    fn jump(&mut self, to: Target, until: Option<Until>, m: usize, score: &mut Score) {
        let jump = &mut score.measures[m].jump;
        if jump.is_none() || (until.is_some() && self.vague.remove(&m)) {
            *jump = Some(Jump { to, until: until.unwrap_or_default() });
            if until.is_none() {
                self.vague.insert(m);
            }
        }
    }

    /// Words, and whether there is a coda sign beside them. Returns `None` if they are about
    /// something else, or whether they say no more than the sign they were taken for.
    pub fn words(&mut self, text: &str, at: Frac, coda: bool, m: usize, score: &mut Score) -> Option<bool> {
        let plain: String = text.to_lowercase().chars().filter(|c| c.is_alphanumeric() || c.is_whitespace()).collect();
        let words: Vec<&str> = plain.split_whitespace().collect();
        if coda {
            // Beside "to", or an instruction for playback, it is the place to leave from.
            if words.contains(&"to") || words.contains(&"al") {
                score.measures[m].to_coda = true;
            } else if !score.measures[m].to_coda && !score.measures[starting(at, m, score)].coda {
                let here = starting(at, m, score);
                self.codas.insert((here, at.is_zero() || here != m));
            }
            return Some(matches!(words[..], [] | ["to"] | ["to", "coda"] | ["al", "coda"] | ["coda"]));
        }
        match words[..] {
            ["fine"] => {
                score.measures[m].fine = true;
                return Some(true);
            }
            ["to", "coda"] => {
                score.measures[m].to_coda = true;
                return Some(true);
            }
            _ => {}
        }
        // "Menuetto D.C." and the like.
        let named = words.first().is_some_and(|w| ["men", "scherzo", "minuet"].iter().any(|n| w.starts_with(n)));
        let rest = &words[usize::from(named)..];
        let (to, rest) = match rest {
            ["dc" | "mdc", rest @ ..] | ["da", "capo", rest @ ..] => (Target::Start, rest),
            ["ds", rest @ ..] | ["dal", "segno", rest @ ..] => (Target::Segno, rest),
            _ => return None,
        };
        let until = match rest {
            _ if rest.contains(&"fine") => Some(Until::Fine),
            _ if rest.contains(&"coda") => Some(Until::Coda),
            _ => None,
        };
        if score.measures[m].jump.is_none() {
            self.worded.insert(m);
        }
        self.jump(to, until, m, score);
        Some(!named && words[0] != "mdc" && matches!(rest, [] | ["al" | "a", _] | ["al", "segno", ..]))
    }

    /// Decides what could not be known before everything was read. Returns whether a jump back is
    /// left without anywhere to stop.
    pub fn settle(&mut self, score: &mut Score) -> bool {
        let leaves = score.measures.iter().any(|m| m.to_coda);
        let mut codas: Vec<(usize, bool)> = std::mem::take(&mut self.codas).into_iter().collect();
        // Of two signs, the first is the place to leave from.
        if !leaves && codas.len() > 1 {
            let (m, starts) = codas.remove(0);
            score.measures[if starts { m.saturating_sub(1) } else { m }].to_coda = true;
        }
        for (m, _) in codas {
            score.measures[m].coda = true;
        }
        let has = |f: fn(&MeasureInfo) -> bool| score.measures.iter().any(f);
        let until = match (has(|m| m.fine), has(|m| m.to_coda)) {
            (true, _) => Until::Fine,
            (_, true) => Until::Coda,
            _ => Until::End,
        };
        for m in std::mem::take(&mut self.vague) {
            score.measures[m].jump.iter_mut().for_each(|j| j.until = until);
        }
        for m in std::mem::take(&mut self.worded) {
            let near = &score.measures[m..score.measures.len().min(m + 3)];
            let within = near.iter().skip(1).take_while(|i| !i.repeat_start).count();
            if let Some(ahead) = near[..=within].iter().position(|i| i.repeat_end.is_some()) {
                let jump = score.measures[m].jump.take();
                score.measures[m + ahead].jump = jump;
            }
        }
        let (fine, leaves) = (score.measures.iter().any(|m| m.fine), score.measures.iter().any(|m| m.to_coda));
        score.measures.iter().filter_map(|m| m.jump).any(|j| match j.until {
            Until::End => true,
            Until::Fine => !fine,
            Until::Coda => !leaves,
        })
    }
}

/// The measure that starts at or after a moment.
fn starting(at: Frac, m: usize, score: &Score) -> usize {
    if at >= score.measures[m].len() && m + 1 < score.measures.len() { m + 1 } else { m }
}

fn bracket(score: &mut Score, from: usize, to: usize, times: &[u8]) {
    for info in score.measures.iter_mut().take(to + 1).skip(from).filter(|i| i.ending.is_empty()) {
        info.ending = times.to_vec();
    }
}
