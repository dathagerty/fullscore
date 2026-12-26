//! One sample sounding: pitch, envelopes, wobble and filter, as the SoundFont specification has
//! them.

use crate::bank::{Bank, GENS, Modulator, Region, g};
use std::ops::Range;
use std::sync::Arc;

/// Frames worked out at a time. Everything but the wave itself changes only between blocks.
pub const BLOCK: usize = 64;
/// Attenuation at which a sound counts as gone, in centibels.
const GONE: f32 = 960.0;

/// Settings that can follow the level while a note is held.
const LIVE: [usize; 8] = [
    g::ATTENUATION, g::FILTER, g::MOD_LFO_PITCH, g::VIB_LFO_PITCH, g::MOD_ENV_PITCH, g::MOD_LFO_FILTER,
    g::MOD_ENV_FILTER, g::MOD_LFO_VOLUME,
];

pub struct Voice {
    waves: Arc<[i16]>,
    /// Place in the sample, in frames.
    phase: f64,
    /// Frames of the sample per frame out, before any wobble.
    step: f64,
    loops: Range<usize>,
    looping: i32,
    end: usize,
    /// Settings with what velocity and key add.
    gens: [f32; GENS],
    modulators: Vec<Modulator>,
    velocity: f32,
    key: f32,
    live: bool,
    level: f32,
    volume: Envelope,
    tone: Envelope,
    mod_lfo: Wobble,
    vib_lfo: Wobble,
    filter: Filter,
    gain: Option<f32>,
    pan: (f32, f32),
    rate: f32,
    released: bool,
    pub done: bool,
}

/// Seconds from the SoundFont's logarithmic units.
fn seconds(timecents: f32) -> f32 {
    if timecents <= -11950.0 { 0.0 } else { (timecents.min(8000.0) / 1200.0).exp2() }
}

fn hertz(cents: f32) -> f32 {
    8.176 * (cents / 1200.0).exp2()
}

impl Voice {
    /// Starts a region, if its sample is ready.
    pub fn new(bank: &Bank, r: &Region, key: u8, velocity: f32, level: f32, detune: f32, rate: f32) -> Option<Voice> {
        let s = &bank.samples[r.sample];
        let waves = bank.waves(r.sample)?.clone();
        if waves.len() < 4 {
            return None;
        }
        let fixed = |i: usize, v: f32| if r.gens[i] >= 0 { r.gens[i] as f32 } else { v };
        let (sounding, velocity) = (fixed(g::FIXED_KEY, f32::from(key)), fixed(g::FIXED_VELOCITY, velocity));
        let mut gens = r.gens.map(|v| v as f32);
        // Hardware players of the format turned sounds down by less than was asked, and files are
        // made with that in mind.
        gens[g::ATTENUATION] *= 0.4;
        for m in r.modulators.iter().filter(|m| !m.is_live()) {
            if let Some(v) = gens.get_mut(usize::from(m.target)) {
                *v += m.value(velocity, sounding, level);
            }
        }
        let live: Vec<Modulator> = r.modulators.iter().filter(|m| m.is_live()).copied().collect();
        // Those that shape the start of a note look at the level once.
        for m in &live {
            let i = usize::from(m.target);
            if i < GENS && !LIVE.contains(&i) {
                gens[i] += m.value(velocity, sounding, level);
            }
        }
        let place = |base: usize, fine: usize, coarse: usize| {
            (base as f32 + gens[fine] + gens[coarse] * 32768.0).clamp(0.0, waves.len() as f32) as usize
        };
        let end = place(waves.len(), g::END, g::END_COARSE).min(waves.len());
        let start = place(0, g::START, g::START_COARSE).min(end.saturating_sub(4));
        let loops = place(s.loops.start, g::LOOP_START, g::LOOP_START_COARSE)
            ..place(s.loops.end, g::LOOP_END, g::LOOP_END_COARSE).min(end);
        let looping = if loops.start + 4 <= loops.end { r.gens[g::LOOPING] & 3 } else { 0 };

        let root = fixed(g::ROOT, f32::from(s.root));
        let cents = (sounding - root) * gens[g::SCALE] + gens[g::COARSE] * 100.0 + gens[g::FINE] + f32::from(s.correction) + detune;
        let angle = (gens[g::PAN] / 1000.0 + 0.5).clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        Some(Voice {
            phase: start as f64,
            step: f64::from(s.rate / rate) * f64::from(cents / 1200.0).exp2(),
            loops,
            looping,
            end,
            volume: Envelope::new(&gens, g::VOL_ENV, sounding, 1.0),
            tone: Envelope::new(&gens, g::MOD_ENV, sounding, 0.0),
            mod_lfo: Wobble::new(gens[g::MOD_LFO_DELAY], gens[g::MOD_LFO_RATE]),
            vib_lfo: Wobble::new(gens[g::VIB_LFO_DELAY], gens[g::VIB_LFO_RATE]),
            filter: Filter::new(gens[g::RESONANCE]),
            gens,
            live: !live.is_empty(),
            modulators: live,
            velocity,
            key: sounding,
            level,
            gain: None,
            pan: (angle.cos(), angle.sin()),
            rate,
            released: false,
            done: false,
            waves,
        })
    }

    pub fn release(&mut self) {
        if !self.released {
            self.released = true;
            self.volume.release();
            self.tone.release();
        }
    }

    /// Stops it at once, but for a moment to avoid a click.
    pub fn cut(&mut self) {
        self.volume.fall = 1000.0 / 0.08;
        self.release();
        self.volume.release();
    }

    pub fn is_released(&self) -> bool {
        self.released
    }

    /// How much of the sample comes through, from 0 to 1.
    pub fn loudness(&self) -> f32 {
        self.gain.unwrap_or(1.0)
    }

    /// Adds the next block to `out`. `level` is what expressive sounds follow, and `scale` turns
    /// the whole voice up or down.
    pub fn render(&mut self, level: f32, scale: f32, out: &mut [[f32; 2]; BLOCK]) {
        let time = BLOCK as f32 / self.rate;
        self.level = level;
        let mut now = self.gens;
        if self.live {
            for m in &self.modulators {
                let i = usize::from(m.target);
                if LIVE.contains(&i) {
                    now[i] += m.value(self.velocity, self.key, level);
                }
            }
        }
        let loud = self.volume.next(time);
        let tone = 1.0 - (self.tone.next(time) / 1000.0).min(1.0);
        let (wave, vibrato) = (self.mod_lfo.next(time), self.vib_lfo.next(time));
        if loud >= GONE && self.volume.is_over() {
            self.done = true;
            return;
        }
        let quiet = now[g::ATTENUATION].max(0.0) + loud + wave * now[g::MOD_LFO_VOLUME];
        let gain = if quiet >= GONE { 0.0 } else { 10f32.powf(-quiet / 200.0) * scale };
        let bend = tone * now[g::MOD_ENV_PITCH] + wave * now[g::MOD_LFO_PITCH] + vibrato * now[g::VIB_LFO_PITCH];
        let step = if bend == 0.0 { self.step } else { self.step * f64::from(bend / 1200.0).exp2() };
        let was = self.gain.replace(gain).unwrap_or(if self.volume.is_abrupt() { gain } else { 0.0 });
        if was == 0.0 && gain == 0.0 {
            // Silent layers of a sound only have to keep their place.
            self.skip(step * BLOCK as f64);
            return;
        }
        let cutoff = now[g::FILTER] + tone * now[g::MOD_ENV_FILTER] + wave * now[g::MOD_LFO_FILTER];
        self.filter.tune(hertz(cutoff.clamp(1500.0, 13500.0)), self.rate);

        let loops = self.looping == 1 || self.looping == 3 && !self.released;
        let (mut g0, rise) = (was, (gain - was) / BLOCK as f32);
        let length = (self.loops.end - self.loops.start.min(self.loops.end)) as f64;
        let limit = if loops { self.loops.end } else { self.end };
        for frame in out.iter_mut() {
            if self.phase >= limit as f64 {
                if !loops {
                    self.done = true;
                    return;
                }
                self.phase -= length * ((self.phase - limit as f64) / length).floor().max(0.0) + length;
            }
            let i = self.phase as usize;
            let t = (self.phase - i as f64) as f32;
            let w = &self.waves;
            // Near a seam, neighbours come from the far side of the loop.
            let at = |j: usize| {
                let j = if loops && j >= limit { j - limit + self.loops.start } else { j };
                w.get(j).copied().map_or(0.0, f32::from)
            };
            let (a, b, c, d) = if i > 0 && i + 2 < limit {
                (f32::from(w[i - 1]), f32::from(w[i]), f32::from(w[i + 1]), f32::from(w[i + 2]))
            } else {
                (at(i.saturating_sub(1)), at(i), at(i + 1), at(i + 2))
            };
            let x = b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)));
            let y = self.filter.next(x) * g0;
            frame[0] += y * self.pan.0;
            frame[1] += y * self.pan.1;
            g0 += rise;
            self.phase += step;
        }
    }

    fn skip(&mut self, frames: f64) {
        self.phase += frames;
        let loops = self.looping == 1 || self.looping == 3 && !self.released;
        if loops {
            let (end, length) = (self.loops.end as f64, (self.loops.end - self.loops.start) as f64);
            if self.phase >= end {
                self.phase = self.loops.start as f64 + (self.phase - end) % length;
            }
        } else if self.phase >= self.end as f64 {
            self.done = true;
        }
    }
}

/// Attenuation over time: 0 at the peak, 1000 for silence.
struct Envelope {
    delay: f32,
    attack: f32,
    hold: f32,
    /// Units per second on the way down.
    decay: f32,
    sustain: f32,
    fall: f32,
    time: f32,
    now: f32,
    letting_go: bool,
    /// The volume envelope rises evenly in amplitude; the other evenly in its own units.
    amplitude: bool,
}

impl Envelope {
    fn new(gens: &[f32; GENS], at: usize, key: f32, amplitude: f32) -> Envelope {
        let by_key = |i: usize| gens[at + i] * (60.0 - key);
        let speed = |t: f32| 1000.0 / seconds(t).max(0.001);
        Envelope {
            delay: seconds(gens[at]),
            attack: seconds(gens[at + 1]),
            hold: seconds(gens[at + 2] + by_key(6)),
            decay: speed(gens[at + 3] + by_key(7)),
            sustain: gens[at + 4].clamp(0.0, 1000.0),
            fall: speed(gens[at + 5].max(-7000.0)),
            time: 0.0,
            now: 1000.0,
            letting_go: false,
            amplitude: amplitude > 0.0,
        }
    }
    /// Whether it starts at the peak, as something struck does.
    fn is_abrupt(&self) -> bool {
        self.delay + self.attack < 0.002
    }
    fn release(&mut self) {
        self.letting_go = true;
    }
    fn is_over(&self) -> bool {
        self.letting_go || self.time > self.delay + self.attack
    }
    fn next(&mut self, dt: f32) -> f32 {
        self.time += dt;
        if self.letting_go {
            self.now = (self.now + self.fall * dt).min(1000.0);
            return self.now;
        }
        let t = self.time - self.delay;
        self.now = if t < 0.0 {
            1000.0
        } else if t < self.attack {
            let up = t / self.attack;
            if self.amplitude { (-200.0 * up.max(1e-5).log10()).min(1000.0) } else { 1000.0 * (1.0 - up) }
        } else {
            ((t - self.attack - self.hold).max(0.0) * self.decay).min(self.sustain)
        };
        self.now
    }
}

/// A triangle wave from -1 to 1 that starts after a while.
struct Wobble {
    delay: f32,
    rate: f32,
    time: f32,
}

impl Wobble {
    fn new(delay: f32, rate: f32) -> Wobble {
        Wobble { delay: seconds(delay), rate: hertz(rate.clamp(-16000.0, 4500.0)), time: 0.0 }
    }
    fn next(&mut self, dt: f32) -> f32 {
        self.time += dt;
        let t = self.time - self.delay;
        if t <= 0.0 {
            return 0.0;
        }
        let p = (t * self.rate + 0.25).fract();
        1.0 - 4.0 * (p - 0.5).abs()
    }
}

/// A resonant low-pass filter.
struct Filter {
    q: f32,
    cutoff: f32,
    b: f32,
    a: (f32, f32),
    s: (f32, f32),
}

impl Filter {
    fn new(centibels: f32) -> Filter {
        let q = 10f32.powf((centibels.clamp(0.0, 960.0) / 10.0 - 3.01) / 20.0);
        Filter { q, cutoff: 0.0, b: 1.0, a: (0.0, 0.0), s: (0.0, 0.0) }
    }
    fn tune(&mut self, cutoff: f32, rate: f32) {
        let cutoff = cutoff.min(rate * 0.45);
        // Gliding avoids steps in the sound when the level jumps.
        let glide = if self.cutoff == 0.0 { cutoff } else { self.cutoff + (cutoff - self.cutoff) * 0.3 };
        if (glide - self.cutoff).abs() < 0.5 {
            return;
        }
        self.cutoff = glide;
        let w = std::f32::consts::TAU * glide / rate;
        let alpha = w.sin() / (2.0 * self.q);
        let a0 = 1.0 + alpha;
        // Resonance raises the peak, so the rest is lowered to match.
        self.b = (1.0 - w.cos()) / (2.0 * a0) / self.q.sqrt().max(1.0);
        self.a = (-2.0 * w.cos() / a0, (1.0 - alpha) / a0);
    }
    fn next(&mut self, x: f32) -> f32 {
        let y = self.b * x + self.s.0;
        self.s.0 = 2.0 * self.b * x - self.a.0 * y + self.s.1;
        self.s.1 = self.b * x - self.a.1 * y;
        y
    }
}

/// One note by itself, with no stage or room, for listening and testing: held for `hold` seconds
/// out of `length`.
pub fn single(bank: &Bank, patch: &crate::Patch, key: u8, level: f32, hold: f32, length: f32, rate: f32) -> Vec<[f32; 2]> {
    let covers = |r: &&Region| r.covers(key, level as u8);
    let mut voices: Vec<Voice> = patch
        .regions
        .iter()
        .filter(covers)
        .filter_map(|r| {
            bank.unpack(r.sample);
            Voice::new(bank, r, key, level, level, 0.0, rate)
        })
        .collect();
    let mut out = Vec::new();
    while (out.len() as f32) < length * rate {
        let mut block = [[0.0; 2]; BLOCK];
        for v in &mut voices {
            if out.len() as f32 >= hold * rate {
                v.release();
            }
            v.render(level, 1.0 / 32768.0, &mut block);
        }
        voices.retain(|v| !v.done);
        out.extend(block);
    }
    out
}
