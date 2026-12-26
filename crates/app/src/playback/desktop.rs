use super::{LEAD, Start, Status};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, SampleFormat, SizedSample, StreamConfig};
use eframe::egui::Context;
use sound::{Bank, Player};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long the sound device is kept after stopping.
const KEEP: Duration = Duration::from_secs(1);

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
    /// Fade out and stop with the next buffer.
    stopping: bool,
    finished: bool,
    failed: Option<String>,
    /// When the last buffer began to be heard, and its place in the performance.
    heard: Option<(Instant, f64)>,
}

fn lock(desk: &Mutex<Desk>) -> MutexGuard<'_, Desk> {
    desk.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Output {
    pub fn new() -> Output {
        Output { device: None, desk: Arc::default(), idle: None }
    }

    pub fn start(&mut self, s: Start) -> Result<(), String> {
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
            let turn = d.turn + 1;
            *d = Desk { turn, speed: s.speed, ..Default::default() };
            turn
        };
        let desk = self.desk.clone();
        std::thread::spawn(move || {
            let mut player = Player::new(s.bank.clone(), s.what, rate);
            player.hear(|t| s.heard[t]);
            let needs = player.needs(s.from);
            let mut waiting = Some(player);
            let mut begin = || {
                let Some(mut player) = waiting.take() else { return true };
                player.seek(s.from);
                let mut d = lock(&desk);
                if d.turn == turn {
                    player.set_speed(d.speed);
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
        d.stopping = true;
        self.idle = Some(Instant::now());
    }

    pub fn set_speed(&mut self, speed: f64) {
        let mut d = lock(&self.desk);
        d.speed = speed;
        if let Some(p) = &mut d.player {
            p.set_speed(speed);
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
            lock(&self.desk).player = None;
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
    let Some(player) = &mut d.player else { return };
    if !d.stopping {
        d.heard = Some((Instant::now() + delay, player.now()));
    }
    player.render(frames);
    if d.stopping {
        let n = frames.len() as f32;
        for (i, f) in frames.iter_mut().enumerate() {
            *f = f.map(|x| x * (1.0 - i as f32 / n));
        }
        d.player = None;
        d.stopping = false;
    } else if player.is_finished() {
        d.finished = true;
    }
}
