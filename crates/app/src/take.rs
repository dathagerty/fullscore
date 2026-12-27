//! Recording: what is played on a keyboard along with the metronome, until it is written down.

use crate::keyboards;
use perform::Performance;
use score::*;
use std::sync::Arc;

/// Seconds before the first beat from which a key counts as meant for it.
const EARLY: f64 = 0.2;
/// Measures there are to play in, beyond the end of the score.
const MORE: usize = 200;

/// Something known about playing: that at a moment by the keyboards' clock, a place in the
/// performance was heard.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub when: f64,
    pub at: f64,
    pub speed: f64,
}

struct Press {
    key: u8,
    /// Seconds into the performance.
    down: f64,
    up: Option<f64>,
}

pub struct Take {
    pub staff: StaffId,
    pub voice: usize,
    /// The measure it starts with.
    pub first: usize,
    pub what: Arc<Performance>,
    keys: Vec<Press>,
    /// Keys that went down or up before it was known when that is in the music.
    waiting: Vec<(f64, u8, bool)>,
    heard: Option<Heard>,
}

impl Take {
    /// Starts at the first beat of a measure.
    pub fn new(score: &Score, staff: StaffId, voice: usize, first: usize) -> Take {
        let what = Arc::new(Performance::new(&to_play_with(score, staff, voice, first)));
        Take { staff, voice, first, what, keys: vec![], waiting: vec![], heard: None }
    }

    /// When it starts and has to end, in seconds.
    pub fn span(&self) -> (f64, f64) {
        (self.what.clock.seconds_at(self.first, Frac::ZERO), self.what.clock.length())
    }

    /// Remembers that a key went down or up, by the keyboards' clock.
    pub fn key(&mut self, when: f64, key: u8, down: bool) {
        self.waiting.push((when, key, down));
        self.settle();
    }

    pub fn all_up(&mut self, when: f64) {
        let held: Vec<u8> = (0..128).filter(|k| self.is_held(*k)).collect();
        held.into_iter().for_each(|k| self.key(when, k, false));
    }

    pub fn is_held(&self, key: u8) -> bool {
        let last = self.waiting.iter().rfind(|w| w.1 == key).map(|w| w.2);
        last.unwrap_or_else(|| self.keys.iter().any(|k| k.key == key && k.up.is_none()))
    }

    /// Where playing has got to. While a measure is still being counted, it stands at the start.
    pub fn heard(&mut self, h: Heard) {
        if h.at > self.span().0 + 1e-6 {
            self.heard = Some(h);
            self.settle();
        }
    }

    fn settle(&mut self) {
        let Some(h) = self.heard else { return };
        for (when, key, down) in std::mem::take(&mut self.waiting) {
            let at = h.at + (when - h.when) * h.speed;
            if let Some(k) = self.keys.iter_mut().rfind(|k| k.key == key && k.up.is_none()) {
                k.up = Some(at);
            }
            if down {
                self.keys.push(Press { key, down: at, up: None });
            }
        }
    }

    /// What was played, keys still held being let go now.
    pub fn finish(mut self, now: f64) -> Vec<Struck> {
        self.all_up(now);
        let start = self.span().0;
        let early = start - EARLY * self.heard.map_or(1.0, |h| h.speed);
        let whole = |seconds: f64| self.what.clock.whole(seconds) - self.what.clock.whole(start);
        let meant = self.keys.iter().filter(|k| k.down >= early);
        meant.map(|k| Struck { key: k.key, down: whole(k.down.max(start)), up: whole(k.up.unwrap_or(k.down)) }).collect()
    }
}

/// The score as it is heard while recording: straight through, going on for as long as anyone
/// could want, and without what is to be replaced.
fn to_play_with(score: &Score, staff: StaffId, voice: usize, first: usize) -> Score {
    let mut doc = Document::new(score.clone());
    doc.edit(|t| t.append_measures(MORE));
    let mut s = doc.score().clone();
    for m in &mut s.measures {
        (m.repeat_start, m.repeat_end, m.jump) = (false, None, None);
        (m.to_coda, m.fine) = (false, false);
        m.ending.clear();
    }
    for m in &mut s.parts[staff.part].staves[staff.staff].measures[first..] {
        m.voices[voice].clear();
    }
    s
}

/// The time now, as keyboards tell it.
pub fn now() -> f64 {
    keyboards::now()
}

#[cfg(test)]
mod tests {
    use super::*;

    const STAFF: StaffId = StaffId { part: 0, staff: 0 };

    fn score() -> Score {
        let mut doc = Document::new(Score::new("", vec![instrument("violin").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
        doc.edit(|t| {
            t.enter(Loc { staff: STAFF, measure: 1, voice: 0, at: Frac::ZERO }, "1/1".parse().unwrap(), &["C4".parse().unwrap()]);
            t.set_info(1, |i| i.repeat_end = Some(2));
        });
        doc.score().clone()
    }

    #[test]
    fn it_is_heard_straight_through_without_what_it_replaces() {
        let t = Take::new(&score(), STAFF, 0, 1);
        assert_eq!(t.what.order.len(), 2 + MORE);
        assert!(t.what.notes.is_empty());
        assert_eq!(t.span().0, 2.0);
        assert_eq!(Take::new(&score(), STAFF, 1, 1).what.notes.len(), 1);
    }

    #[test]
    fn keys_are_placed_once_the_music_starts() {
        let mut t = Take::new(&score(), STAFF, 0, 1);
        let counting = Heard { when: 10.0, at: 2.0, speed: 0.5 };
        // Trying a key while the beats are counted, and one a little early for the first.
        t.key(9.0, 50, true);
        t.key(9.2, 50, false);
        t.key(11.95, 60, true);
        t.heard(counting);
        assert!(t.is_held(60) && !t.is_held(50));
        // It started at 12, and goes at half speed: a beat takes a second.
        t.heard(Heard { when: 12.5, at: 2.25, speed: 0.5 });
        t.key(13.0, 60, false);
        t.key(13.0, 62, true);
        t.heard(Heard { when: 14.0, at: 3.0, speed: 0.5 });
        assert!(t.is_held(62));
        let struck = t.finish(15.0);
        assert_eq!(struck, [Struck { key: 60, down: 0.0, up: 0.25 }, Struck { key: 62, down: 0.25, up: 0.75 }]);
    }

    #[test]
    fn nothing_is_written_if_the_music_never_started() {
        let mut t = Take::new(&score(), STAFF, 0, 0);
        t.key(1.0, 60, true);
        t.heard(Heard { when: 1.0, at: 0.0, speed: 1.0 });
        assert_eq!(t.finish(2.0), []);
    }
}
