//! The order in which measures are played.

use crate::*;
use std::ops::Range;

/// More measures than any performance has, in case signs send it round for ever.
const LONGEST: usize = 100_000;

impl Score {
    /// Every measure in the order it is played, following repeats, endings and jumps. After a jump
    /// back, repeats are not taken again and only last endings are played, as is the custom.
    pub fn playing_order(&self) -> Vec<usize> {
        let info = &self.measures;
        let mut out = Vec::with_capacity(info.len());
        // Where the present repeat goes back to, and which time through it this is.
        let (mut start, mut time) = (0, 1);
        let mut jumped: Option<Until> = None;
        // Jumps made: each only once.
        let mut made = vec![false; info.len()];
        let (mut m, mut returning) = (0, false);
        while m < info.len() && out.len() < LONGEST {
            let i = &info[m];
            let past_endings = m > 0 && !info[m - 1].ending.is_empty() && i.ending.is_empty();
            if !returning && (i.repeat_start || past_endings) {
                (start, time) = (m, 1);
            }
            returning = false;
            if !i.ending.is_empty() {
                let mine = if jumped.is_some() { i.ending.contains(&self.last_time(m)) } else { i.ending.contains(&time) };
                // Coming straight from an ending with no repeat sign, or from a repeat with no
                // bracket over its first ending, this one is simply next.
                let next = m > 0
                    && out.last() == Some(&(m - 1))
                    && (!info[m - 1].ending.is_empty() || info[m - 1].repeat_end.is_some());
                if !mine && next {
                    time = i.ending[0];
                } else if !mine {
                    m = self.ending_at(m).end;
                    continue;
                }
            }
            out.push(m);
            match jumped {
                Some(Until::Fine) if i.fine => break,
                Some(Until::Coda) if i.to_coda => {
                    let ahead = (m + 1..info.len()).find(|c| info[*c].coda);
                    let Some(coda) = ahead.or_else(|| info.iter().position(|c| c.coda)) else { break };
                    jumped = Some(Until::End);
                    m = coda;
                    continue;
                }
                None if i.repeat_end.is_some_and(|n| time < n.max(self.last_time(m))) => {
                    time += 1;
                    (m, returning) = (start, true);
                    continue;
                }
                _ => {}
            }
            if i.repeat_end.is_some() && i.ending.is_empty() {
                (start, time) = (m + 1, 1);
            }
            if let Some(j) = i.jump.filter(|_| !made[m]) {
                made[m] = true;
                jumped = Some(j.until);
                m = match j.to {
                    Target::Start => 0,
                    Target::Segno => (0..=m).rev().find(|s| info[*s].segno).unwrap_or(0),
                };
                continue;
            }
            m += 1;
        }
        out
    }

    /// The measures under the same ending bracket as this one.
    pub fn ending_at(&self, measure: usize) -> Range<usize> {
        let same = |m: &usize| self.measures[*m].ending == self.measures[measure].ending;
        let start = (0..measure).rev().take_while(same).last().unwrap_or(measure);
        start..(measure..self.measures.len()).take_while(same).last().unwrap_or(measure) + 1
    }

    /// Whether the bracket over an ending comes down at the end of this measure, rather than being
    /// left open because the music simply goes on.
    pub fn ending_closes(&self, measure: usize) -> bool {
        let i = &self.measures[measure];
        i.repeat_end.is_some() || i.barline != Barline::Single
    }

    /// The highest number among this ending and those beside it, or 0 outside endings. Endings
    /// that follow a lower-numbered one belong to the same repeat.
    fn last_time(&self, measure: usize) -> u8 {
        let top = |m: usize| self.measures[m].ending.last().copied().unwrap_or(0);
        let ahead = (measure + 1..self.measures.len()).map(top);
        let mut last = top(measure);
        for n in ahead.take_while(|n| *n > 0) {
            if n < last {
                break;
            }
            last = n;
        }
        last
    }
}
