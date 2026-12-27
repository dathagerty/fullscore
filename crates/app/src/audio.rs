//! Saving what playback sounds like as a file. It takes a while, and is done a little on each frame,
//! as there are no threads in a browser.

use crate::keyboards::now;
use crate::theme;
use eframe::egui::{Button, ProgressBar, RichText, Ui};
use perform::Performance;
use score::Score;
use sound::{Bank, Encoder, Format, Need, Player};
use std::collections::VecDeque;
use std::sync::Arc;

const RATE: u32 = 48000;
/// Seconds to work in each frame.
const SLICE: f64 = 0.03;

/// What to save, as chosen in the dialog.
pub struct Recording {
    /// The parts to hear, if not all.
    only: Option<Vec<usize>>,
    /// Those that are shown, if not all are.
    shown: Option<Vec<usize>>,
    speed: f32,
    metronome: bool,
    format: Format,
    begun: bool,
    making: Option<Box<Making>>,
    /// The file, once it is there.
    made: Option<Vec<u8>>,
}

pub enum Outcome {
    /// To be saved, and what it is a file of.
    Save(Vec<u8>, Format),
    Cancel,
}

struct Making {
    bank: Arc<Bank>,
    what: Arc<Performance>,
    needs: VecDeque<Need>,
    /// How many there were.
    all: usize,
    player: Player,
    file: Encoder,
}

impl Recording {
    pub fn new(score: &Score, shown: &[usize]) -> Recording {
        let shown = (shown.len() < score.parts.len()).then(|| shown.to_vec());
        Recording { only: shown.clone(), shown, speed: 1.0, metronome: false, format: Format::Wav, begun: false, making: None, made: None }
    }

    /// The one part it is of, if so.
    pub fn part(&self) -> Option<usize> {
        self.only.as_ref().filter(|o| o.len() == 1).map(|o| o[0])
    }

    /// Shows the dialog, and gets on with the work once asked to. `bank` gives the sounds when they
    /// have been read.
    pub fn show(&mut self, ui: &mut Ui, score: &Score, bank: impl FnOnce() -> Option<Arc<Bank>>) -> Option<Outcome> {
        if self.begun {
            return self.progress(ui, score, bank);
        }
        if let Some(shown) = &self.shown {
            let name = if let [p] = shown[..] { score.parts[p].instrument.name.clone() } else { "The parts shown".into() };
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.only, None, "Everyone");
                ui.selectable_value(&mut self.only, Some(shown.clone()), name);
            });
        }
        ui.horizontal(|ui| {
            ui.label("Speed");
            let mut percent = (self.speed * 100.0).round();
            if ui.add(eframe::egui::Slider::new(&mut percent, 25.0..=200.0).step_by(5.0).suffix(" %")).changed() {
                self.speed = percent / 100.0;
            }
        });
        ui.checkbox(&mut self.metronome, "Metronome, counting a measure first").on_hover_text("To practise with");
        ui.horizontal(|ui| {
            ui.label("Kind of file");
            ui.selectable_value(&mut self.format, Format::Wav, "WAV").on_hover_text("Every program and device reads it");
            ui.selectable_value(&mut self.format, Format::Flac, "FLAC").on_hover_text("The same sound in about half the space");
        });
        ui.label(RichText::new("As loud as the mixer says, and with the sounds chosen for playing.").small().color(theme::FAINT));
        ui.add_space(8.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if ui.add(Button::new(RichText::new("Save…").strong()).fill(theme::ACCENT)).clicked() {
                self.begun = true;
            }
            if ui.button("Cancel").clicked() {
                out = Some(Outcome::Cancel);
            }
        });
        out
    }

    fn progress(&mut self, ui: &mut Ui, score: &Score, bank: impl FnOnce() -> Option<Arc<Bank>>) -> Option<Outcome> {
        if self.made.is_none() {
            ui.ctx().request_repaint();
            if self.making.is_none() {
                self.making = bank().map(|b| Box::new(self.begin(score, b)));
            }
            let end = now() + SLICE;
            while let Some(m) = &mut self.making
                && now() < end
            {
                if m.work() {
                    self.made = self.making.take().map(|m| m.file.finish());
                }
            }
        }
        // Browsers let a page save only what was just asked for.
        if !cfg!(target_arch = "wasm32") && let Some(file) = self.made.take() {
            return Some(Outcome::Save(file, self.format));
        }
        let done = self.made.as_ref().map(|f| format!("Ready: {:.0} MB", (f.len() as f64 / 1e6).max(1.0)));
        let far = if done.is_some() { 1.0 } else { self.making.as_ref().map_or(0.0, |m| m.far()) };
        ui.add(ProgressBar::new(far).text(done.clone().unwrap_or_else(|| "Playing it to a file…".into())));
        ui.add_space(8.0);
        let mut out = None;
        ui.horizontal(|ui| {
            if done.is_some() && ui.add(Button::new(RichText::new("Save").strong()).fill(theme::ACCENT)).clicked() {
                out = self.made.take().map(|f| Outcome::Save(f, self.format));
            }
            if ui.button("Cancel").clicked() {
                out = Some(Outcome::Cancel);
            }
        });
        out
    }

    fn begin(&self, score: &Score, bank: Arc<Bank>) -> Making {
        let what = Arc::new(Performance::new(score));
        let mut player = Player::new(bank.clone(), what.clone(), RATE as f32);
        let level = |part: usize| if self.only.as_ref().is_none_or(|o| o.contains(&part)) { score.gain(part) } else { 0.0 };
        player.set_levels(|t| level(what.tracks[t].staff.part));
        player.set_speed(f64::from(self.speed));
        player.set_metronome(self.metronome);
        let needs: VecDeque<Need> = player.needs(0.0).into_iter().filter(|n| n.at.is_finite()).collect();
        if self.metronome { player.count_in(0.0) } else { player.seek(0.0) }
        Making { bank, what, all: needs.len(), needs, player, file: Encoder::new(self.format, RATE) }
    }
}

impl Making {
    /// Does a little. Returns whether that was all.
    fn work(&mut self) -> bool {
        if let Some(n) = self.needs.pop_front() {
            self.bank.unpack(n.sample);
            return false;
        }
        if self.player.now() >= self.what.clock.length() - 1e-6 {
            self.player.set_metronome(false);
        }
        let mut frames = [[0.0f32; 2]; 2048];
        self.player.render(&mut frames);
        self.file.push(&frames);
        self.player.is_finished()
    }

    /// How much is done, from 0 to 1. Unpacking the sounds counts as a tenth.
    fn far(&self) -> f32 {
        let unpacked = 1.0 - self.needs.len() as f32 / self.all.max(1) as f32;
        let played = self.player.now() / self.what.end().max(self.what.clock.length()).max(0.1);
        unpacked * 0.1 + (played as f32).min(1.0) * 0.9
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use score::*;

    fn made(r: &Recording, s: &Score) -> Vec<f32> {
        let bank = Arc::new(Bank::new(include_bytes!("../../../sounds/orchestra.sf3")).unwrap());
        let mut m = r.begin(s, bank);
        while !m.work() {}
        assert!(m.far() > 0.99);
        m.file.finish()[44..].chunks(4).map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32767.0).collect()
    }

    fn loud(sound: &[f32], from: f64, to: f64) -> f32 {
        let at = |t: f64| ((t * f64::from(RATE)) as usize).min(sound.len());
        sound[at(from)..at(to)].iter().fold(0.0, |m, x| m.max(x.abs()))
    }

    #[test]
    fn a_file_has_what_was_asked_for() {
        // The flute plays in the first measure and the oboe in the second, two seconds each.
        let mut doc = Document::new(Score::new("", vec![instrument("flute").unwrap(), instrument("oboe").unwrap()], 2, TimeSig::new(4, 4), Key::new(0)));
        doc.edit(|t| for part in 0..2 {
            t.enter(Loc { staff: StaffId { part, staff: 0 }, measure: part, voice: 0, at: Frac::ZERO }, "1/2".parse().unwrap(), &["A4".parse().unwrap()]);
        });
        let s = doc.score();
        let both = made(&Recording::new(s, &[0, 1]), s);
        assert!(loud(&both, 0.2, 0.8) > 0.01 && loud(&both, 2.2, 2.8) > 0.01);
        assert!((3.5..8.0).contains(&(both.len() as f64 / f64::from(RATE))));
        let one = made(&Recording::new(s, &[1]), s);
        assert!(loud(&one, 0.0, 1.9) < 1e-3 && loud(&one, 2.2, 2.8) > 0.01);
        // A measure is counted first, at half the speed, and nothing clicks after the end.
        let slow = made(&Recording { speed: 0.5, metronome: true, ..Recording::new(s, &[1]) }, s);
        for beat in 0..12 {
            assert!(loud(&slow, f64::from(beat), f64::from(beat) + 0.1) > 0.05, "beat {beat}");
        }
        assert!(loud(&slow, 12.0, 60.0) < 0.05);
    }
}
