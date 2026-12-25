//! The room: a network of delays feeding each other, each losing its high notes a little faster
//! than its low ones.

const LINES: usize = 8;
/// Lengths in milliseconds, chosen so that echoes don't fall together.
const DELAYS: [f32; LINES] = [41.3, 47.9, 53.3, 59.1, 67.7, 73.9, 83.1, 91.7];
/// How long sound takes to fall away, in seconds.
const TAIL: f32 = 2.1;
/// Before the first echo, in milliseconds.
const GAP: f32 = 18.0;

pub struct Hall {
    lines: [Vec<f32>; LINES],
    at: [usize; LINES],
    keep: [f32; LINES],
    dull: [f32; LINES],
    soft: f32,
    gap: Vec<[f32; 2]>,
    gap_at: usize,
}

impl Hall {
    pub fn new(rate: f32) -> Hall {
        let frames = |ms: f32| (ms * rate / 1000.0) as usize;
        Hall {
            lines: DELAYS.map(|d| vec![0.0; frames(d).max(1)]),
            at: [0; LINES],
            keep: DELAYS.map(|d| 10f32.powf(-3.0 * d / 1000.0 / TAIL)),
            dull: [0.0; LINES],
            soft: (-std::f32::consts::TAU * 5200.0 / rate).exp(),
            gap: vec![[0.0; 2]; frames(GAP).max(1)],
            gap_at: 0,
        }
    }

    /// What comes back from the room for one frame sent into it.
    pub fn next(&mut self, sent: [f32; 2]) -> [f32; 2] {
        let x = std::mem::replace(&mut self.gap[self.gap_at], sent);
        self.gap_at = (self.gap_at + 1) % self.gap.len();
        let mut back = [0.0; LINES];
        for (i, b) in back.iter_mut().enumerate() {
            let v = self.lines[i][self.at[i]] * self.keep[i];
            self.dull[i] = v + (self.dull[i] - v) * self.soft;
            *b = self.dull[i];
        }
        // Every line hears every other, evenly.
        let shared = back.iter().sum::<f32>() * (2.0 / LINES as f32);
        for i in 0..LINES {
            self.lines[i][self.at[i]] = back[i] - shared + x[i % 2] * 0.5;
            self.at[i] = (self.at[i] + 1) % self.lines[i].len();
        }
        let side = |s: usize| back[s] - back[s + 2] + back[s + 4] - back[s + 6];
        [side(0) * 0.5, side(1) * 0.5]
    }
}
