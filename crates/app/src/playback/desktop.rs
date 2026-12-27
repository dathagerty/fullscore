use super::{LEAD, OVERLAP, Start, Status};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use eframe::egui::Context;
use perform::Performance;
use sound::{Bank, Player};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long the sound device is kept after stopping, as the next note written needs it at once.
const KEEP: Duration = Duration::from_secs(10);
/// Seconds in which a key let go falls silent.
const LETTING_GO: f32 = 0.15;

pub fn read_sounds(tx: Sender<Result<Bank, String>>, _: Context) {
    static OURS: &[u8] = include_bytes!("../../../../sounds/orchestra.sf3");
    let _ = tx.send(Bank::new(OURS).map_err(|e| e.to_string()));
}

pub struct Output {
    device: Option<(cpal::Stream, f32)>,
    desk: Arc<Mutex<Desk>>,
    idle: Option<Instant>,
}

/// Shared with the sound device's thread.
#[derive(Default)]
struct Desk {
    player: Option<Player>,
    /// Counts starts and stops, so that a late preparation knows it is no longer wanted.
    turn: u64,
    speed: f64,
    levels: Vec<f32>,
    metronome: bool,
    passage: Option<(f64, f64)>,
    /// Seconds it takes the device to play one frame.
    frame: f32,
    /// What played before, still fading out.
    fading: Vec<Fading>,
    /// Keys being held, and what is heard of them.
    held: Vec<(u8, Fading)>,
    finished: bool,
    failed: Option<String>,
    /// When the last buffer began to be heard, and its place in the performance.
    heard: Option<(Instant, f64)>,
}

struct Fading {
    player: Player,
    gain: f32,
    /// What the gain loses with each frame.
    loss: f32,
}

impl Desk {
    fn fade(&mut self, seconds: f32) {
        if let Some(player) = self.player.take() {
            self.fading.push(Fading { player, gain: 1.0, loss: self.frame / seconds });
        }
    }

    /// Lets one key fade, or all.
    fn let_go(&mut self, key: Option<u8>) {
        for (_, mut f) in self.held.extract_if(.., |h| key.is_none_or(|k| k == h.0)) {
            f.loss = self.frame / LETTING_GO;
            self.fading.push(f);
        }
    }
}

fn lock(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Output {
    pub fn new() -> Output {
        Output { device: None, desk: Arc::default(), idle: None }
    }

    pub fn start(&mut self, s: Start) -> Result<(), String> {
        if lock(&self.desk).failed.take().is_some() {
            self.device = None;
        }
        let rate = match &self.device {
            Some((_, rate)) => *rate,
            None => {
                let (stream, rate) = open(self.desk.clone()).map_err(|e| format!("Can't play sound: {}.", e.trim_end_matches('.')))?;
                self.device = Some((stream, rate));
                rate
            }
        };
        self.idle = None;
        let turn = {
            let mut d = lock(&self.desk);
            d.fade(OVERLAP);
            (d.turn, d.speed, d.frame) = (d.turn + 1, s.speed, 1.0 / rate);
            (d.levels, d.metronome, d.passage) = (s.levels.clone(), s.metronome, s.passage);
            (d.finished, d.heard) = (false, None);
            d.turn
        };
        let desk = self.desk.clone();
        std::thread::spawn(move || {
            let mut player = Player::new(s.bank.clone(), s.what, rate);
            player.set_levels(|t| s.levels[t]);
            let needs = player.needs(s.passage.map_or(s.from, |p| p.0.min(s.from)));
            let mut waiting = Some(player);
            let mut begin = || {
                let Some(mut player) = waiting.take() else { return true };
                let levels = lock(&desk).levels.clone();
                player.set_levels(|t| levels[t]);
                if s.count_in { player.count_in(s.from) } else { player.seek(s.from) }
                let mut d = lock(&desk);
                if d.turn == turn {
                    player.set_speed(d.speed);
                    player.set_levels(|t| d.levels[t]);
                    player.set_metronome(d.metronome);
                    player.set_passage(d.passage);
                    d.player = Some(player);
                }
                d.turn == turn
            };
            for n in needs {
                if n.at > s.from + LEAD && !begin() || lock(&desk).turn != turn {
                    return;
                }
                s.bank.unpack(n.sample);
            }
            begin();
        });
        Ok(())
    }

    pub fn stop(&mut self) {
        let mut d = lock(&self.desk);
        d.turn += 1;
        d.fade(0.03);
        d.let_go(None);
        (d.finished, d.heard) = (false, None);
        self.idle = Some(Instant::now());
    }

    /// Lets a note be heard over what is playing.
    pub fn press(&mut self, key: u8, bank: &Arc<Bank>, what: Arc<Performance>) {
        let Some((_, rate)) = &self.device else { return };
        let mut player = Player::new(bank.clone(), what, *rate);
        player.needs(0.0).iter().for_each(|n| bank.unpack(n.sample));
        player.seek(0.0);
        let mut d = lock(&self.desk);
        d.let_go(Some(key));
        d.held.push((key, Fading { player, gain: 1.0, loss: 0.0 }));
    }
    pub fn let_go(&mut self, key: u8) {
        lock(&self.desk).let_go(Some(key));
    }

    pub fn set_speed(&mut self, speed: f64) {
        let mut d = lock(&self.desk);
        d.speed = speed;
        if let Some(p) = &mut d.player {
            p.set_speed(speed);
        }
    }

    pub fn set_levels(&mut self, levels: &[f32]) {
        let mut d = lock(&self.desk);
        d.levels = levels.to_vec();
        if let Some(p) = &mut d.player {
            p.set_levels(|t| levels[t]);
        }
    }

    pub fn set_metronome(&mut self, on: bool) {
        let mut d = lock(&self.desk);
        d.metronome = on;
        if let Some(p) = &mut d.player {
            p.set_metronome(on);
        }
    }

    pub fn set_passage(&mut self, passage: Option<(f64, f64)>) {
        let mut d = lock(&self.desk);
        d.passage = passage;
        if let Some(p) = &mut d.player {
            p.set_passage(passage);
        }
    }

    pub fn status(&mut self) -> Status {
        let mut d = lock(&self.desk);
        if let Some(e) = d.failed.take() {
            drop(d);
            self.device = None;
            return Status::Failed(format!("The sound stopped: {e}."));
        }
        if d.finished {
            return Status::Finished;
        }
        match d.heard {
            // Before the instant it is heard, elapsed time counts as none.
            Some((_, at)) if d.player.as_ref().is_some_and(Player::is_counting) => Status::At(at),
            Some((when, at)) => Status::At(at + when.elapsed().as_secs_f64() * d.speed),
            None => Status::Preparing,
        }
    }

    /// Lets go of the sound device when it has not been needed for a while.
    pub fn rest(&mut self, ctx: &Context) {
        let Some(since) = self.idle else { return };
        if since.elapsed() >= KEEP {
            self.device = None;
            self.idle = None;
            lock(&self.desk).fading.clear();
        } else {
            ctx.request_repaint_after(KEEP);
        }
    }
}

fn open(desk: Arc<Mutex<Desk>>) -> Result<(cpal::Stream, f32), String> {
    #[cfg(target_os = "ios")]
    crate::ios::be_heard();
    let device = cpal::default_host().default_output_device().ok_or("no loudspeaker or headphones were found")?;
    let config = device.default_output_config().map_err(|e| e.to_string())?;
    let format = config.sample_format();
    let config: StreamConfig = config.into();
    let rate = config.sample_rate as f32;
    let stream = match format {
        SampleFormat::F32 => stream::<f32>(&device, config, desk),
        SampleFormat::I16 => stream::<i16>(&device, config, desk),
        SampleFormat::U16 => stream::<u16>(&device, config, desk),
        SampleFormat::I32 => stream::<i32>(&device, config, desk),
        SampleFormat::F64 => stream::<f64>(&device, config, desk),
        other => return Err(format!("the sound device wants {other} samples")),
    };
    let stream = stream.and_then(|s| s.play().map(|()| s)).map_err(|e| e.to_string())?;
    Ok((stream, rate))
}

fn stream<T: SizedSample + FromSample<f32>>(device: &cpal::Device, config: StreamConfig, desk: Arc<Mutex<Desk>>) -> Result<cpal::Stream, cpal::Error> {
    let channels = usize::from(config.channels).max(1);
    let failing = desk.clone();
    let mut frames = Vec::new();
    device.build_output_stream(
        config,
        move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            frames.clear();
            frames.resize(out.len() / channels, [0.0f32; 2]);
            let time = info.timestamp();
            fill(&mut lock(&desk), &mut frames, time.playback.duration_since(time.callback));
            for (to, [l, r]) in out.chunks_mut(channels).zip(&frames) {
                if let [only] = to {
                    *only = T::from_sample((l + r) * 0.5);
                    continue;
                }
                for (i, s) in to.iter_mut().enumerate() {
                    *s = T::from_sample(match i {
                        0 => *l,
                        1 => *r,
                        _ => 0.0,
                    });
                }
            }
        },
        move |e| {
            // Falling behind for a moment is heard, but playing goes on.
            use cpal::ErrorKind::*;
            if !matches!(e.kind(), Xrun | RealtimeDenied | DeviceChanged) {
                lock(&failing).failed = Some(e.to_string().trim_end_matches('.').into());
            }
        },
        None,
    )
}

fn fill(d: &mut Desk, frames: &mut [[f32; 2]], delay: Duration) {
    if let Some(player) = &mut d.player {
        let (when, at, counting) = (Instant::now() + delay, player.now(), player.is_counting());
        player.render(frames);
        // The music may start within this buffer, once everything has been counted.
        let whole = f64::from(d.frame) * frames.len() as f64;
        let still = if counting { (whole - (player.now() - at) / d.speed.max(0.1)).max(0.0) } else { 0.0 };
        d.heard = Some((when + Duration::from_secs_f64(still), at));
        d.finished |= player.is_finished();
    }
    for f in d.fading.iter_mut().chain(d.held.iter_mut().map(|h| &mut h.1)) {
        for out in frames.chunks_mut(64) {
            let mut own = [[0.0f32; 2]; 64];
            f.player.render(&mut own[..out.len()]);
            for (o, x) in out.iter_mut().zip(own) {
                *o = [o[0] + x[0] * f.gain, o[1] + x[1] * f.gain];
                f.gain = (f.gain - f.loss).max(0.0);
            }
        }
    }
    d.fading.retain(|f| f.gain > 0.0);
    d.held.retain(|h| !h.1.player.is_finished());
}

#[cfg(test)]
mod tests {
    use super::*;
    use score::*;

    #[test]
    fn a_new_note_begins_while_the_last_one_fades() {
        let bank = Arc::new(Bank::new(include_bytes!("../../../../sounds/orchestra.sf3")).unwrap());
        let score = Score::new("", vec![instrument("oboe").unwrap()], 1, TimeSig::new(4, 4), Key::new(0));
        let at = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
        let note = |name: &str| {
            let what = Performance::glimpse(&score, at, &[name.parse().unwrap()]);
            let mut p = Player::new(bank.clone(), Arc::new(what), 48000.0);
            p.needs(0.0).iter().for_each(|n| bank.unpack(n.sample));
            p.seek(0.0);
            p
        };
        let mut d = Desk { frame: 1.0 / 48000.0, player: Some(note("A4")), ..Default::default() };
        let hear = |d: &mut Desk, seconds: f32| {
            let mut out = vec![[0.0; 2]; (seconds * 48000.0) as usize];
            out.chunks_mut(500).for_each(|b| fill(d, b, Duration::ZERO));
            out
        };
        let loud = |x: &[[f32; 2]]| x.iter().fold(0.0f32, |m, f| m.max(f[0].abs()));
        let first = hear(&mut d, 0.3);
        assert!(loud(&first[..4800]) > 0.02, "heard within a tenth of a second: {}", loud(&first[..4800]));
        d.fade(OVERLAP);
        d.player = Some(note("C5"));
        let both = hear(&mut d, 0.3);
        assert!(d.fading.is_empty() && loud(&both) < 1.0);
        // The first sample after the change goes on from the last before it.
        assert!((both[0][0] - first.last().unwrap()[0]).abs() < 0.05);
        hear(&mut d, 5.0);
        assert!(d.finished);
        d.fade(0.03);
        assert!(loud(&hear(&mut d, 0.1)[2000..]) == 0.0 && d.fading.is_empty());
    }

    #[test]
    fn it_is_known_when_the_music_starts_after_counting() {
        let bank = Arc::new(Bank::new(include_bytes!("../../../../sounds/orchestra.sf3")).unwrap());
        let score = Score::new("", vec![instrument("oboe").unwrap()], 2, TimeSig::new(4, 4), Key::new(0));
        let mut player = Player::new(bank, Arc::new(Performance::new(&score)), 48000.0);
        player.count_in(0.0);
        let mut d = Desk { frame: 1.0 / 48000.0, speed: 1.0, player: Some(player), ..Default::default() };
        // Four beats take two seconds, which end within the last of these buffers.
        let mut rendered = 0.0;
        while d.player.as_ref().unwrap().is_counting() {
            fill(&mut d, &mut vec![[0.0; 2]; 7000], Duration::from_secs(100));
            rendered += 7000.0 / 48000.0;
        }
        let (when, at) = d.heard.unwrap();
        let after = when.duration_since(Instant::now()).as_secs_f64() - 100.0;
        assert_eq!(at, 0.0);
        assert!((rendered - 7000.0 / 48000.0 + after - 2.0).abs() < 0.02, "{rendered} {after}");
    }

    #[test]
    fn a_key_is_heard_until_it_is_let_go() {
        let bank = Arc::new(Bank::new(include_bytes!("../../../../sounds/orchestra.sf3")).unwrap());
        let score = Score::new("", vec![instrument("oboe").unwrap()], 1, TimeSig::new(4, 4), Key::new(0));
        let at = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };
        let mut player = Player::new(bank.clone(), Arc::new(Performance::held(&score, at, &["A4".parse().unwrap()], 6.0)), 48000.0);
        player.needs(0.0).iter().for_each(|n| bank.unpack(n.sample));
        player.seek(0.0);
        let mut d = Desk { frame: 1.0 / 48000.0, held: vec![(69, Fading { player, gain: 1.0, loss: 0.0 })], ..Default::default() };
        let loud = |d: &mut Desk| {
            let mut out = vec![[0.0f32; 2]; 48000];
            out.chunks_mut(500).for_each(|b| fill(d, b, Duration::ZERO));
            out[24000..].iter().fold(0.0f32, |m, f| m.max(f[0].abs()))
        };
        assert!(loud(&mut d) > 0.02);
        d.let_go(Some(70));
        assert!(loud(&mut d) > 0.02, "that was another key");
        d.let_go(Some(69));
        assert_eq!(loud(&mut d), 0.0);
        assert!(d.held.is_empty() && d.fading.is_empty());
    }
}
