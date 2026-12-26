//! Making up what a percussionist plays: which sounds, where each is written, and with what head.

use crate::app::{Named, confirm, field, icon_button, tool};
use crate::paint::{Camera, Painter};
use crate::theme;
use eframe::egui::{Button, Mesh, RichText, ScrollArea, Sense, Shape, Ui, vec2};
use engrave::{Engraver, Flow, Rect, View};
use score::*;

/// Sounds in each measure of the picture.
const ROW: usize = 8;
/// The line of a one-line staff.
const LINE: i32 = 34;
/// More steps than there are on any staff.
const FAR: i32 = 30;

/// What a sound is usually called.
fn sound(key: u8, program: u8) -> Option<&'static str> {
    sounds(program).find(|s| s.key == key).map(|s| s.name)
}

pub struct Kit {
    old: Instrument,
    now: Instrument,
    /// Where each sound was written before, if it is not new.
    was: Vec<Option<Pitch>>,
    chosen: usize,
    picking: Option<Pick>,
}

enum Pick {
    New,
    Instead,
}

/// New sounds for an instrument.
pub struct Change {
    pub old: Instrument,
    pub new: Instrument,
    /// Where each sound that stays was written, and where it is now.
    pub moved: Vec<(Pitch, Pitch)>,
}

/// What came of showing it.
#[derive(Default)]
pub struct Outcome {
    pub change: Option<Change>,
    pub done: bool,
    /// A sound to be heard.
    pub heard: Option<(Instrument, Pitch)>,
}

impl Kit {
    /// `at` is where the sound to begin with is written.
    pub fn new(old: &Instrument, at: Option<Pitch>) -> Kit {
        let was = old.kit.iter().map(|d| Some(d.at)).collect();
        let chosen = old.kit.iter().position(|d| Some(d.at) == at).unwrap_or(0);
        Kit { old: old.clone(), now: old.clone(), was, chosen, picking: None }
    }

    pub fn title(&self) -> &'static str {
        match self.picking {
            Some(Pick::New) => "Add a sound",
            Some(Pick::Instead) => "Choose its sound",
            None => "Sounds",
        }
    }

    pub fn show(&mut self, ui: &mut Ui, painter: &mut Painter) -> Outcome {
        let mut out = Outcome::default();
        if self.picking.is_some() {
            self.pick(ui, &mut out);
            return out;
        }
        let height = ui.ctx().content_rect().height();
        // A phone on its side has no room for all of this at once.
        ScrollArea::vertical().id_salt("kit").max_height(height - 150.0).auto_shrink([false, true]).show(ui, |ui| self.all(ui, painter, &mut out));
        if let Some(ok) = confirm(ui, "Apply") {
            out.done = true;
            if ok {
                for d in &mut self.now.kit {
                    d.name = d.name.trim().into();
                    if d.name.is_empty() {
                        d.name = sound(d.key, self.now.program).unwrap_or("Sound").into();
                    }
                }
                let moved = self.was.iter().zip(&self.now.kit).filter_map(|(was, d)| Some(((*was)?, d.at)));
                out.change = Some(Change { old: self.old.clone(), new: self.now.clone(), moved: moved.collect() });
            }
        }
        out
    }

    fn all(&mut self, ui: &mut Ui, painter: &mut Painter, out: &mut Outcome) {
        ui.label(RichText::new(&self.now.name).color(theme::FAINT));
        self.picture(ui, painter);
        let height = ui.ctx().content_rect().height();
        ScrollArea::vertical().id_salt("sounds").max_height((height * 0.2).max(100.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for (i, d) in self.now.kit.iter().enumerate() {
                    if tool(ui, &d.name, i == self.chosen, true).clicked() {
                        self.chosen = i;
                        out.heard = Some((self.now.clone(), d.at));
                    }
                }
            });
        });
        if ui.add_enabled(self.now.kit.len() < MOST_DRUMS, Button::new("Add a sound…")).clicked() {
            self.picking = Some(Pick::New);
        }
        ui.separator();
        self.chosen_one(ui, painter, out);
        ui.separator();
        let mut line = self.now.lines == 1;
        if ui.checkbox(&mut line, "A staff of one line").changed() {
            self.now.lines = if line { 1 } else { 5 };
        }
    }

    /// Everything about the chosen sound.
    fn chosen_one(&mut self, ui: &mut Ui, painter: &mut Painter, out: &mut Outcome) {
        let i = self.chosen;
        field(ui, "Name", &mut self.now.kit[i].name);
        ui.horizontal_wrapped(|ui| {
            for (sign, name, by) in [("⏶", "Written higher", 1), ("⏷", "Written lower", -1)] {
                let here = self.now.kit[i].at.diatonic();
                // Past any line that has all the sounds it can hold.
                let to = (1..FAR).find_map(|n| self.now.free_place(here + by * n, Some(i)));
                if tool(ui, sign, false, to.is_some()).on_hover_text(name).named(name).clicked()
                    && let Some(to) = to
                {
                    self.now.kit[i].at = to;
                }
            }
            for (head, name) in [
                (Head::Normal, "Round head"),
                (Head::X, "Cross"),
                (Head::CircleX, "Cross in a circle"),
                (Head::Diamond, "Diamond"),
                (Head::Triangle, "Triangle"),
            ] {
                let ch = engrave::head_glyph(head, Base::Quarter);
                if icon_button(ui, painter, &[ch], 46.0, self.now.kit[i].head == head, true, name).clicked() {
                    self.now.kit[i].head = head;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            let d = &self.now.kit[i];
            let sound = sound(d.key, self.now.program).unwrap_or("another");
            if ui.add(Button::new(format!("Sound: {sound}…"))).clicked() {
                self.picking = Some(Pick::Instead);
            }
            if ui.button("Listen").clicked() {
                out.heard = Some((self.now.clone(), d.at));
            }
            if ui.add_enabled(self.now.kit.len() > 1, Button::new("Remove")).on_hover_text("Its notes go to the sound nearest to it").clicked() {
                self.now.kit.remove(i);
                self.was.remove(i);
                self.chosen = i.min(self.now.kit.len() - 1);
            }
        });
    }

    fn pick(&mut self, ui: &mut Ui, out: &mut Outcome) {
        let height = ui.ctx().content_rect().height() * 0.55;
        let mut found = None;
        ScrollArea::vertical().id_salt("all sounds").max_height(height).show(ui, |ui| {
            for s in sounds(self.now.program) {
                if ui.add(Button::new(s.name).min_size(vec2(ui.available_width(), 0.0)).right_text("")).clicked() {
                    found = Some(s);
                }
            }
        });
        ui.add_space(8.0);
        if ui.button("Back").clicked() {
            self.picking = None;
        }
        let Some(s) = found else { return };
        if matches!(self.picking, Some(Pick::New)) {
            let usual: Pitch = s.at.parse().expect("a pitch");
            let at = if self.now.lines == 1 { LINE } else { usual.diatonic() };
            let near = (0..FAR).flat_map(|n| [at + n, at - n]).find_map(|d| self.now.free_place(d, None));
            let Some(at) = near else { return };
            self.now.kit.push(Drum { name: s.name.into(), at, head: s.head, key: s.key });
            self.was.push(None);
            self.chosen = self.now.kit.len() - 1;
        } else {
            let d = &mut self.now.kit[self.chosen];
            // A name of one's own stays.
            let usual = sound(d.key, self.now.program) == Some(&d.name[..]);
            d.key = s.key;
            if usual {
                d.name = s.name.into();
            }
        }
        self.picking = None;
        out.heard = Some((self.now.clone(), self.now.kit[self.chosen].at));
    }

    /// The sounds as they will be written, with the chosen one marked.
    fn picture(&self, ui: &mut Ui, painter: &mut Painter) {
        let first = self.chosen / ROW * ROW;
        let shown = &self.now.kit[first..self.now.kit.len().min(first + ROW)];
        let plain = Instrument { name: String::new(), short: String::new(), ..self.now.clone() };
        let mut doc = Document::new(Score::new("", vec![plain], 1, TimeSig::new(ROW as u8, 4), Key::new(0)));
        doc.edit(|t| {
            for (i, d) in shown.iter().enumerate() {
                let loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::new(i as i64, 4) };
                t.enter(loc, Dur::new(Base::Quarter), &[d.at]);
            }
        });
        let layout = Engraver::default().layout(&doc, &View::full(doc.score(), false), Flow::Continuous);
        let mut scene = layout.draw(doc.score(), Rect::EVERYTHING);
        // The time signature is nobody's concern here.
        scene.items.retain(|i| !matches!(i.shape, engrave::Shape::Glyph { ch: '\u{E080}'..='\u{E089}', .. }));
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
        ui.painter().rect_filled(rect, 6.0, theme::PAPER);
        let size = layout.size();
        let zoom = ((rect.width() - 16.0) / size.x).min(10.0);
        // The middle of the staff in the middle.
        let middle = layout.staff_tops().first().map_or(size.y / 2.0, |t| t + 2.0);
        let cam = Camera { origin: rect.center() - vec2(size.x / 2.0, middle) * zoom, zoom };
        let mut mesh = Mesh::default();
        let chosen = Frac::new((self.chosen - first) as i64, 4);
        painter.scene(&scene, cam, 1.0 / ui.ctx().pixels_per_point(), &mut mesh, |i| match i.elem {
            Some(e) if e.loc.at == chosen => theme::ACCENT,
            _ => theme::INK,
        });
        ui.painter().with_clip_rect(rect).add(Shape::mesh(mesh));
    }
}
