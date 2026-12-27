use crate::bank::{Bank, Patch, g};
use crate::hall::Hall;
use crate::stage::{Seat, lift, patch, seat};
use crate::colour::Shape;
use crate::voice::{BLOCK, Voice};
use perform::{Beat, Colour, Manner, Performance, Weight};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

/// Most samples sounding at once. A tutti with doubled strings uses about half of this.
const VOICES: usize = 320;
/// Overall loudness, set so that a full orchestra playing fff just reaches the limiter.
const MASTER: f32 = 0.45 / 32768.0;
/// How long percussion rings if nothing stops it, in seconds.
const RING: f64 = 15.0;
/// How long the room rings on after the last note, in seconds.
const TAIL: f32 = 2.0;

/// How loud the metronome is, beside a limit of 1.
const CLICK: f32 = 0.3;

/// Plays a performance, from anywhere, at any speed.
pub struct Player {
    bank: Arc<Bank>,
    what: Arc<Performance>,
    rate: f32,
    /// Place in the performance, in its own seconds.
    now: f64,
    speed: f64,
    /// Index of the next note to start.
    next: usize,
    seats: Vec<Seat>,
    patches: HashMap<(usize, Manner, Colour), Arc<Patch>>,
    /// What gives tracks another colour, by track and that colour, with what they are playing.
    shapes: Vec<Coloured>,
    /// How loud each track is to be, 0 being silent, and how loud it is on the way there.
    levels: Vec<f32>,
    levels_now: Vec<f32>,
    /// Tracks just brought in, whose held notes are to be joined.
    joining: Vec<usize>,
    master: f32,
    master_now: f32,
    voices: Vec<Sounding>,
    hall: Hall,
    limit: f32,
    block: [[f32; 2]; BLOCK],
    /// The block after that, already worked out so that loud moments are seen coming.
    ahead: [[f32; 2]; BLOCK],
    /// Seconds since a note could last be heard.
    quiet: f32,
    /// Frames of the block already given out.
    used: usize,
    /// Whether the metronome sounds while playing.
    clicking: bool,
    clicks: Vec<Click>,
    count: Option<Count>,
    /// What to play over and over, from when to when.
    passage: Option<(f64, f64)>,
}

/// One tap of the metronome.
struct Click {
    weight: Weight,
    /// Frames since it began.
    age: usize,
}

/// Beats being counted before the music starts.
struct Count {
    beats: Vec<Beat>,
    length: f64,
    /// Seconds since it began, as if at the usual speed.
    now: f64,
}

impl Click {
    /// A short tap, higher the more it stands out.
    fn next(&mut self, rate: f32) -> f32 {
        let (pitch, loud) = match self.weight {
            Weight::Measure => (1760.0, 1.0),
            Weight::Group => (1320.0, 0.8),
            Weight::Beat => (1175.0, 0.55),
        };
        let t = self.age as f32 / rate;
        self.age += 1;
        let rise = (t / 0.0005).min(1.0);
        (t * pitch * std::f32::consts::TAU).sin() * rise * (-t / 0.018).exp() * loud * CLICK
    }
}

struct Sounding {
    voice: Voice,
    track: usize,
    /// Which of the shapes it goes through.
    shape: Option<usize>,
    end: f64,
    class: i32,
    accent: f32,
    gain: f32,
    /// The level it started at, for sounds that can't follow it by themselves.
    from: Option<f32>,
}

/// A sample that will be wanted, and when.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Need {
    pub sample: usize,
    pub at: f64,
}

impl Player {
    pub fn new(bank: Arc<Bank>, what: Arc<Performance>, rate: f32) -> Player {
        let mut patches = HashMap::new();
        let mut colours = HashSet::new();
        for n in &what.notes {
            let t = &what.tracks[n.track];
            patches.entry((n.track, n.manner, n.colour)).or_insert_with(|| Arc::new(patch(&bank, t, n.manner, n.colour)));
            colours.insert((n.track, n.colour));
        }
        let shapes = shapes(&what, colours.into_iter(), rate);
        Player {
            seats: what.tracks.iter().map(seat).collect(),
            levels: vec![1.0; what.tracks.len()],
            levels_now: vec![1.0; what.tracks.len()],
            joining: Vec::new(),
            master: master(&what, |_| true),
            master_now: master(&what, |_| true),
            patches,
            shapes,
            rate,
            now: 0.0,
            speed: 1.0,
            next: 0,
            voices: Vec::new(),
            hall: Hall::new(rate),
            limit: 1.0,
            block: [[0.0; 2]; BLOCK],
            ahead: [[0.0; 2]; BLOCK],
            quiet: 0.0,
            used: BLOCK,
            clicking: false,
            clicks: Vec::new(),
            count: None,
            passage: None,
            bank,
            what,
        }
    }

    /// Seconds into the performance, at its own speed.
    pub fn now(&self) -> f64 {
        self.now
    }
    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed.clamp(0.1, 4.0);
    }
    /// Whether a metronome sounds along with the music.
    pub fn set_metronome(&mut self, on: bool) {
        self.clicking = on;
    }
    /// Goes back to the start of a passage whenever its end is reached, or with `None` plays on.
    pub fn set_passage(&mut self, passage: Option<(f64, f64)>) {
        self.passage = passage;
    }
    /// Whether it is still counting before starting to play.
    pub fn is_counting(&self) -> bool {
        self.count.is_some()
    }
    /// Sets how loud each track is beside the others: 1 is as usual, and 0 silent. While playing,
    /// this comes about smoothly.
    pub fn set_levels(&mut self, levels: impl Fn(usize) -> f32) {
        for (track, now) in self.levels.iter_mut().enumerate() {
            let new = levels(track).max(0.0);
            if *now == 0.0 && new > 0.0 && !self.joining.contains(&track) {
                self.joining.push(track);
            }
            *now = new;
        }
        self.master = master(&self.what, |t| self.levels[t] > 0.0);
    }
    /// Whether the last note has died away.
    pub fn is_finished(&self) -> bool {
        self.passage.is_none() && self.next == self.what.notes.len() && self.quiet > TAIL
    }

    /// Goes to a place, joining notes already being held there.
    pub fn seek(&mut self, seconds: f64) {
        self.stand(seconds);
        self.join(|_| true);
    }

    /// Goes to a place, and counts a measure before playing from there.
    pub fn count_in(&mut self, seconds: f64) {
        self.stand(seconds);
        let (beats, length) = self.what.count_in(self.now);
        self.count = Some(Count { beats, length, now: 0.0 });
    }

    /// From the end of a passage to its start in time, letting go of what is held.
    fn go_back(&mut self, start: f64) {
        for s in &mut self.voices {
            let end = if self.what.tracks[s.track].kit { s.end } else { s.end.min(self.now) };
            s.end = end + start - self.now;
        }
        // Those now over are let go before others are joined.
        self.voices.iter_mut().filter(|s| s.end <= start).for_each(|s| s.voice.release());
        self.now = start;
        self.next = self.what.notes.partition_point(|n| n.start < start - 1e-6);
        self.join(|_| true);
    }

    fn stand(&mut self, seconds: f64) {
        self.clicks.clear();
        self.count = None;
        self.now = seconds.max(0.0);
        self.voices.clear();
        self.used = BLOCK;
        self.quiet = 0.0;
        self.ahead = [[0.0; 2]; BLOCK];
        self.hall = Hall::new(self.rate);
        let colours: Vec<_> = self.shapes.iter().map(|s| (s.0, s.1)).collect();
        self.shapes = shapes(&self.what, colours.into_iter(), self.rate);
        let now = self.now;
        self.next = self.what.notes.partition_point(|n| n.start < now - 1e-6);
        (self.levels_now, self.master_now) = (self.levels.clone(), self.master);
        self.joining.clear();
    }

    /// Starts notes that some tracks have been holding for a while.
    fn join(&mut self, which: impl Fn(usize) -> bool) {
        let what = self.what.clone();
        for n in &what.notes[..self.next] {
            if n.end > self.now + 0.05 && which(n.track) && what.tracks[n.track].sustains(n.manner) {
                self.start(n);
            }
        }
    }

    /// The samples needed from a place on, each once, in the order they come up. Those of silent
    /// tracks are last, and never needed unless they are brought in.
    pub fn needs(&self, from: f64) -> Vec<Need> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        let notes = || self.what.notes.iter().filter(|n| n.end > from);
        let heard = |n: &&perform::Note| self.levels[n.track] > 0.0;
        for n in notes().filter(heard).chain(notes().filter(|n| !heard(n))) {
            let t = &self.what.tracks[n.track];
            let velocity = velocity(t.level.at(n.start) + n.accent);
            for r in self.patches[&(n.track, n.manner, n.colour)].regions.iter().filter(|r| r.covers(n.key, velocity)) {
                if seen.insert(r.sample) {
                    let at = if heard(&n) { n.start.max(from) } else { f64::INFINITY };
                    out.push(Need { sample: r.sample, at });
                }
            }
        }
        out
    }

    fn start(&mut self, n: &perform::Note) {
        if self.levels[n.track] == 0.0 {
            return;
        }
        let t = &self.what.tracks[n.track];
        let level = t.level.at(n.start.max(self.now)) + n.accent;
        let patch = &self.patches[&(n.track, n.manner, n.colour)];
        let follow = t.sustains(n.manner);
        let from = (follow && !patch.is_expressive()).then_some(level.max(1.0));
        let Seat { detune, gain, .. } = self.seats[n.track];
        let gain = gain * lift(t, n.manner);
        let shape = self.shapes.iter().position(|s| (s.0, s.1) == (n.track, n.colour));
        // Struck once, percussion rings however long the note written.
        let end = if t.kit { n.start + RING } else { n.end };
        let struck = || patch.regions.iter().filter(|r| r.covers(n.key, velocity(level)));
        for s in self.voices.iter_mut().filter(|s| t.kit && s.track == n.track && s.class > 0) {
            if struck().any(|r| r.gens[g::CLASS] == s.class) {
                s.voice.cut();
            }
        }
        for r in struck() {
            let class = r.gens[g::CLASS];
            if let Some(voice) = Voice::new(&self.bank, r, n.key, f32::from(velocity(level)), level, detune, self.rate) {
                self.voices.push(Sounding { voice, track: n.track, shape, end, class, accent: n.accent, gain, from });
            }
        }
        while self.voices.len() > VOICES {
            // Something dying away will be missed least.
            let cost = |s: &Sounding| s.voice.loudness() + if s.voice.is_released() { 0.0 } else { 10.0 };
            let quietest = (0..self.voices.len()).min_by(|a, b| cost(&self.voices[*a]).total_cmp(&cost(&self.voices[*b])));
            self.voices.swap_remove(quietest.unwrap_or(0));
        }
    }

    fn advance(&mut self) {
        let whole = BLOCK as f64 / f64::from(self.rate) * self.speed;
        // To the nearest block, so as to stay in time.
        let end = self.passage.map_or(f64::INFINITY, |p| p.1);
        if let Some((start, end)) = self.passage.filter(|_| self.count.is_none())
            && self.now + whole / 2.0 >= end
        {
            self.go_back(start);
        }
        let what = self.what.clone();
        let due = |beats: &[Beat], now: f64| -> Vec<Click> {
            let begun = |t: f64| beats.partition_point(|b| b.at < t - 1e-6);
            beats[begun(now)..begun(now + whole)].iter().map(|b| Click { weight: b.weight, age: 0 }).collect()
        };
        // The music stands still until everything has been counted.
        let step = match &mut self.count {
            Some(c) if c.now < c.length - 1e-6 => {
                self.clicks.extend(due(&c.beats, c.now));
                c.now += whole;
                0.0
            }
            counted => {
                if counted.take().is_some() {
                    self.join(|_| true);
                }
                if self.clicking {
                    self.clicks.extend(due(&what.beats, self.now));
                }
                whole
            }
        };
        if !self.joining.is_empty() {
            // What has not faded yet only comes back.
            let mut new = std::mem::take(&mut self.joining);
            new.retain(|t| self.voices.iter().all(|s| s.track != *t));
            self.join(|t| new.contains(&t));
        }
        while let Some(n) = what.notes.get(self.next).filter(|n| step > 0.0 && n.start < (self.now + step).min(end - 1e-6)) {
            self.start(n);
            self.next += 1;
        }
        // Accents pass in about a third of a second.
        let fade = (-(BLOCK as f32) / self.rate / 0.15).exp();
        // Changes of level take a little less than a tenth of a second.
        let near = 1.0 - (-(BLOCK as f32) / self.rate / 0.03).exp();
        for (now, to) in self.levels_now.iter_mut().zip(&self.levels) {
            *now += (to - *now) * near;
            if (*now - to).abs() < 1e-4 {
                *now = *to;
            }
        }
        let master_was = self.master_now;
        self.master_now += (self.master - master_was) * near;
        let mut dry = [[0.0f32; 2]; BLOCK];
        let mut sent = [[0.0f32; 2]; BLOCK];
        for s in &mut self.voices {
            if self.now >= s.end {
                s.voice.release();
            }
            let level = (what.tracks[s.track].level.at(self.now) + s.accent).clamp(1.0, 127.0);
            s.accent *= fade;
            // Without tone that follows the level, loudness alone has to do.
            let scale = self.levels_now[s.track] * s.gain * s.from.map_or(1.0, |f| (level / f).powi(2));
            let mut own = [[0.0f32; 2]; BLOCK];
            s.voice.render(level, scale, &mut own);
            match s.shape {
                Some(i) => self.shapes[i].3.iter_mut().zip(&own).for_each(|(a, b)| *a = [a[0] + b[0], a[1] + b[1]]),
                None => mix(&self.seats[s.track], &own, &mut dry, &mut sent),
            }
        }
        for (track, _, shape, own) in &mut self.shapes {
            shape.apply(own);
            mix(&self.seats[*track], own, &mut dry, &mut sent);
            *own = [[0.0; 2]; BLOCK];
        }
        let silent = |t: usize| self.levels[t] == 0.0 && self.levels_now[t] == 0.0;
        self.voices.retain(|s| !s.voice.done && !silent(s.track));
        let faint = self.voices.iter().all(|s| s.voice.is_released() && s.voice.loudness() < 0.001);
        self.quiet = if faint && step > 0.0 { self.quiet + BLOCK as f32 / self.rate } else { 0.0 };
        self.block = self.ahead;
        let mut peak = 0.0f32;
        for (i, ((out, d), w)) in self.ahead.iter_mut().zip(&dry).zip(&sent).enumerate() {
            let back = self.hall.next(*w);
            let master = master_was + (self.master_now - master_was) * i as f32 / BLOCK as f32;
            let tap: f32 = self.clicks.iter_mut().map(|c| c.next(self.rate)).sum();
            *out = [(d[0] + back[0]) * master + tap, (d[1] + back[1]) * master + tap];
            peak = peak.max(out[0].abs()).max(out[1].abs());
        }
        // Turns down smoothly before anything too loud, and comes back slowly.
        let was = self.limit;
        self.limit = (0.95 / peak.max(1e-6)).min(was + (1.0 - was) * 0.002);
        for (i, out) in self.block.iter_mut().enumerate() {
            let g = was + (self.limit - was) * i as f32 / BLOCK as f32;
            *out = out.map(|x| x * g);
        }
        self.clicks.retain(|c| (c.age as f32) < self.rate * 0.2);
        self.now += step;
        self.used = 0;
    }

    /// Fills `out` with the frames that come next, left and right.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        for frame in out {
            if self.used == BLOCK {
                self.advance();
            }
            *frame = self.block[self.used];
            self.used += 1;
        }
    }
}

/// Puts what a player plays in its place on the stage.
fn mix(seat: &Seat, own: &[[f32; 2]; BLOCK], dry: &mut [[f32; 2]; BLOCK], sent: &mut [[f32; 2]; BLOCK]) {
    let angle = (seat.pan * 0.5 + 0.5) * std::f32::consts::FRAC_PI_2;
    let (l, r) = (angle.cos() * std::f32::consts::SQRT_2, angle.sin() * std::f32::consts::SQRT_2);
    for ((d, w), x) in dry.iter_mut().zip(sent).zip(own) {
        let y = [x[0] * l, x[1] * r];
        d[0] += y[0];
        d[1] += y[1];
        w[0] += y[0] * seat.room;
        w[1] += y[1] * seat.room;
    }
}

type Coloured = (usize, Colour, Shape, [[f32; 2]; BLOCK]);

fn shapes(what: &Performance, colours: impl Iterator<Item = (usize, Colour)>, rate: f32) -> Vec<Coloured> {
    colours.filter_map(|(t, colour)| Some((t, colour, Shape::new(&what.tracks[t], colour, rate)?, [[0.0; 2]; BLOCK]))).collect()
}

/// Fewer players are turned up, though not so far as to sound like an orchestra.
fn master(what: &Performance, heard: impl Fn(usize) -> bool) -> f32 {
    let staves: HashSet<_> = what.tracks.iter().enumerate().filter(|t| heard(t.0) && !t.1.extra).map(|t| t.1.staff).collect();
    MASTER * (20.0 / staves.len().max(1) as f32).sqrt().clamp(1.0, 3.0)
}

fn velocity(level: f32) -> u8 {
    level.round().clamp(1.0, 127.0) as u8
}
