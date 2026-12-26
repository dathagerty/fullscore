//! Colours a sound as a mute or the place of the bow does, where the file has no samples of it.

use crate::voice::BLOCK;
use perform::{Colour, Track};
use std::f32::consts::TAU;

/// Reshapes the sound of one track.
pub struct Shape {
    stages: Vec<Stage>,
    gain: f32,
}

/// One bend in the balance of low and high, in decibels at and beyond a frequency.
enum Bend {
    /// Everything above.
    High,
    /// Everything below.
    Low,
    /// Only what is near.
    Peak,
}

impl Shape {
    /// `None` when the sound is right as it is.
    pub fn new(t: &Track, colour: Colour, rate: f32) -> Option<Shape> {
        use Bend::*;
        // Larger instruments have everything lower.
        let size = match &t.instrument[..] {
            "viola" => 0.8,
            "cello" => 0.5,
            "double-bass" => 0.35,
            "horn-f" | "tenor-horn" => 0.55,
            "trombone" | "trombone-tc" | "alto-trombone" | "baritone-horn" | "euphonium" | "euphonium-tc" => 0.6,
            "bass-trombone" => 0.5,
            "tuba" | "bass-eb" | "bass-bb" => 0.35,
            _ => 1.0,
        };
        let (bends, gain): (&[(Bend, f32, f32)], f32) = match colour {
            Colour::Plain => return None,
            // The weight on the bridge stops it from passing on what is high.
            Colour::Muted if t.family == perform::Family::Strings => (&[(High, 1500.0, -12.0), (High, 4500.0, -7.0), (Peak, 700.0, 2.0)], 0.7),
            Colour::Muted if t.has_mute() => return None,
            // Only a thin gap lets the sound out, which keeps back what is low.
            Colour::Muted => (&[(Low, 1100.0, -10.0), (Peak, 1900.0, 7.0), (High, 6500.0, -4.0)], 1.2),
            Colour::Fingerboard => (&[(High, 2200.0, -8.0), (Peak, 1300.0, -2.0)], 0.9),
            Colour::Bridge => (&[(Low, 900.0, -7.0), (High, 2600.0, 8.0)], 1.0),
        };
        let stages = bends.iter().map(|(bend, at, by)| Stage::new(bend, at * size, *by, rate)).collect();
        Some(Shape { stages, gain })
    }

    pub fn apply(&mut self, block: &mut [[f32; 2]; BLOCK]) {
        for frame in block {
            for s in &mut self.stages {
                *frame = s.next(*frame);
            }
            *frame = frame.map(|x| x * self.gain);
        }
    }
}

struct Stage {
    b: [f32; 3],
    a: [f32; 2],
    left: [f32; 2],
    right: [f32; 2],
}

impl Stage {
    /// After Robert Bristow-Johnson's "Audio EQ Cookbook".
    fn new(bend: &Bend, at: f32, by: f32, rate: f32) -> Stage {
        let w = TAU * at.min(rate * 0.45) / rate;
        let (sin, cos) = w.sin_cos();
        let a = 10f32.powf(by / 40.0);
        let (b, d) = match bend {
            Bend::Peak => {
                let alpha = sin / 2.4;
                ([1.0 + alpha * a, -2.0 * cos, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * cos, 1.0 - alpha / a])
            }
            Bend::High | Bend::Low => {
                // The two shelves are mirror images.
                let c = if matches!(bend, Bend::High) { cos } else { -cos };
                let sign = if matches!(bend, Bend::High) { 1.0 } else { -1.0 };
                let slope = a.sqrt() * sin * std::f32::consts::SQRT_2;
                let (up, down) = (a + 1.0, a - 1.0);
                (
                    [a * (up + down * c + slope), -2.0 * sign * a * (down + up * c), a * (up + down * c - slope)],
                    [up - down * c + slope, 2.0 * sign * (down - up * c), up - down * c - slope],
                )
            }
        };
        Stage { b: b.map(|x| x / d[0]), a: [d[1] / d[0], d[2] / d[0]], left: [0.0; 2], right: [0.0; 2] }
    }

    fn next(&mut self, x: [f32; 2]) -> [f32; 2] {
        let (b, a) = (self.b, self.a);
        let run = |x: f32, s: &mut [f32; 2]| {
            let y = b[0] * x + s[0];
            // Numbers too small to hear would slow down some processors.
            s[0] = b[1] * x - a[0] * y + s[1] + 1e-12;
            s[1] = b[2] * x - a[1] * y;
            y
        };
        [run(x[0], &mut self.left), run(x[1], &mut self.right)]
    }
}
