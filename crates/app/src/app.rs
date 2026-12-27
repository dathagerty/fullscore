//! The window: bars of controls around the canvas, and dialogs.

use crate::audio::{Outcome, Recording};
use crate::canvas::{Canvas, beat_name, shortcuts};
use crate::editor::{Editor, Paper, Selection, Spot};
use crate::files::{self, Reply};
use crate::kit::Kit;
use crate::keyboards::{self, Keyboards};
use crate::paint::{Painter, icon};
use crate::playback::Playback;
use crate::players::{Change, Players, Takes};
use crate::shelf::{self, Shelf};
use crate::take::{self, Take};
use crate::theme::{self, TOUCH};
use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{
    self, Align, Button, Color32, Layout as Flow, Mesh, Panel, Response, RichText, Role, ScrollArea, Sense, Shape, Ui, WidgetInfo,
    vec2,
};
use perform::{FASTER, SLOWER};
use score::*;
use std::sync::mpsc::{Receiver, Sender, channel};

/// Where the open score was kept before there was a shelf, and still is where a browser has no room for one.
const SAVED: &str = "score";
const HEARS: &str = "hears";
const LOOPS: &str = "loops";
const METRONOME: &str = "metronome";
const COUNTS_IN: &str = "counts-in";
const SHORTEST: &str = "shortest-recorded";
const RANGES: &str = "ranges";
const ENSEMBLES: &str = "ensembles";
const KEYBOARDS: &str = "keyboards";
/// Below this width, the window is treated as a phone's.
const PHONE: f32 = 600.0;

pub struct App {
    ed: Editor,
    canvas: Canvas,
    playback: Playback,
    /// What is being recorded.
    take: Option<Take>,
    /// The shortest note a recording is written with.
    shortest: Base,
    /// The key of the piano on the screen that is down while recording.
    pressed: Option<u8>,
    keyboards: Keyboards,
    piano: bool,
    octave: i32,
    /// The ratio being made up in the menu of tuplets.
    odd: Tuplet,
    dialog: Dialog,
    /// Sets of instruments the user has made.
    ensembles: Vec<Ensemble>,
    notice: Option<(String, f64)>,
    tx: Sender<Reply>,
    rx: Receiver<Reply>,
    /// Within a long note, the beat that a dynamic is to go on.
    beat: Option<Frac>,
    shelf: Shelf,
    /// The open score's place on the shelf and the title it had there, once it has been put there.
    place: Option<(String, String)>,
    /// Version last written there, or `UNSAVED`.
    stored: u64,
    /// Which score is to be opened next time.
    next: Option<String>,
    /// The score was also in the old place, which is cleared once the shelf has it.
    moving: bool,
    /// What last went wrong with storing, so as to say it once.
    trouble: Option<String>,
    fitted: bool,
    /// Nothing of the score has been shown yet.
    fresh: bool,
    /// The next fit should show everything, however small.
    fit_whole: bool,
}

/// How often the score is saved, if it has changed.
const SAVES: std::time::Duration = std::time::Duration::from_secs(5);

/// A version that no score has.
const UNSAVED: u64 = u64::MAX;

#[derive(Default)]
enum Dialog {
    #[default]
    None,
    New(NewScore),
    Instruments(Players),
    /// Who shares a staff in the condensed score.
    Sharing,
    /// When there are earlier versions of the open score from, once that is known.
    Versions(Option<Vec<u64>>),
    /// What a player takes up in the middle of the score.
    Takes(Takes),
    /// What the percussionist of a part has to play.
    Sounds { part: usize, kit: Box<Kit> },
    /// How loud each part is played.
    Mixer,
    /// The scores on the shelf, once they are known, and which is about to be deleted.
    Shelf { all: Option<Vec<shelf::Entry>>, deleting: Option<usize> },
    Header(Header),
    /// Where to go in the score, as typed.
    GoTo(String),
    /// The whole score, by one of the named intervals.
    Transpose { by: usize, up: bool },
    /// How long a measure is, in notes of a value.
    Length { measure: usize, beats: u8, unit: u8 },
    /// A time signature: from which measure, how it is written and how its beats go together, as typed.
    Time { measure: usize, beats: u8, unit: u8, groups: String, shown: bool },
    Tempo { measure: usize, at: Frac, text: String, quarters: f32 },
    /// A gradual change of tempo, or the end of it: where, and whether one is there.
    Pace { measure: usize, at: Frac, len: Frac, text: String, way: PaceWords, to: Option<f32>, old: bool },
    /// Paper for the full score or one part, and whether every part is to have the same.
    Pages { part: Option<usize>, pages: Pages, all: bool },
    /// What a rehearsal mark says.
    Rehearsal { measure: usize, text: String },
    /// Words for the selection: whether they are expression, and what they say.
    Words { expression: bool, text: String },
    /// The chord symbol at a place, as it is read there.
    Chord { at: Spot, text: String },
    /// Saving the sound as a file.
    Audio(Recording),
    /// What an imported file held that the score can't.
    Lost(Vec<String>),
}

struct NewScore {
    title: String,
    composer: String,
    ensemble: Ensemble,
    /// While its instruments are being changed.
    players: Option<Players>,
    beats: u8,
    unit: u8,
    /// How many beats come before the first barline.
    pickup: u8,
    fifths: i8,
    measures: usize,
}

impl Default for NewScore {
    fn default() -> Self {
        let ensemble = Ensemble { name: "Symphony orchestra".into(), instruments: orchestra() };
        NewScore { title: String::new(), composer: String::new(), ensemble, players: None, beats: 4, unit: 4, pickup: 0, fifths: 0, measures: 32 }
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::install(&cc.egui_ctx);
        #[cfg(target_os = "ios")]
        cc.egui_ctx.add_plugin(crate::reach::Reach);
        // A two-finger pinch belongs to the score; shortcuts must not zoom the whole interface.
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let shelf = Shelf::new(cc.egui_ctx.clone());
        let old = |key| cc.storage.and_then(|s| s.get_string(key));
        let last = old(shelf::OPEN).and_then(|id| Some((shelf.read(&id)?, id)));
        let mut trouble = None;
        let mut read = |text: &str| from_json(text).inspect_err(|e| trouble = Some(format!("Couldn't open the last score. {e}"))).ok();
        let (score, place, moving) = match last {
            Some((text, id)) => match read(&text) {
                Some(s) => (Some(s), Some(id), false),
                None => (None, None, false),
            },
            None => {
                let s = old(SAVED).and_then(|t| read(&t));
                let moving = s.is_some() && shelf.works();
                (s, None, moving)
            }
        };
        let mut playback = Playback::new();
        let on = |key| cc.storage.and_then(|s| s.get_string(key)).is_some_and(|t| t == "yes");
        let mut canvas = Canvas::default();
        canvas.ranges = cc.storage.and_then(|s| s.get_string(RANGES)).is_none_or(|t| t != "no");
        playback.set_metronome(on(METRONOME));
        playback.loops = on(LOOPS);
        playback.counts_in = on(COUNTS_IN);
        playback.hears = cc.storage.and_then(|s| s.get_string(HEARS)).is_none_or(|t| t != "no");
        let mut keyboards = Keyboards::new();
        let wanted = cc.storage.and_then(|s| s.get_string(KEYBOARDS)).map_or(Keyboards::USUALLY, |t| t == "yes");
        keyboards.use_them(wanted && Keyboards::possible(), &cc.egui_ctx);
        let (tx, rx) = channel();
        let place = place.zip(score.as_ref().map(|s| s.header.title.clone()));
        let mut ed = Editor::new(score.unwrap_or_else(demo));
        ed.notice = trouble;
        App {
            stored: if moving { UNSAVED } else { ed.doc.saved() },
            next: None,
            beat: None,
            shelf,
            place,
            moving,
            trouble: None,
            ed,
            canvas,
            playback,
            keyboards,
            piano: false,
            octave: 4,
            take: None,
            shortest: if old(SHORTEST).is_some_and(|t| t == "8") { Base::Eighth } else if old(SHORTEST).is_some_and(|t| t == "32") { Base::N32 } else { Base::N16 },
            pressed: None,
            odd: Tuplet { actual: 5, normal: 6 },
            dialog: Dialog::None,
            ensembles: cc.storage.and_then(|s| s.get_string(ENSEMBLES)).map_or(vec![], |t| ensembles_from_json(&t)),
            notice: None,
            tx,
            rx,
            fitted: false,
            fresh: true,
            fit_whole: false,
        }
    }

    /// Opens a score that isn't on the shelf yet.
    fn load(&mut self, score: Score) {
        self.keep();
        self.playback.stop();
        self.ed = Editor::new(score);
        self.place = None;
        self.stored = UNSAVED;
        self.fitted = false;
        self.fresh = true;
        self.dialog = Dialog::None;
    }

    fn receive(&mut self, ctx: &egui::Context) {
        self.look_at_shelf();
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        for f in dropped {
            files::dropped(f, self.tx.clone(), ctx.clone());
        }
        #[cfg(not(target_arch = "wasm32"))]
        crate::given::take(ctx).into_iter().for_each(|r| self.tx.send(r).expect("we have the other end"));
        while let Ok(r) = self.rx.try_recv() {
            match r {
                Reply::Opened { name, bytes } if files::is_soundfont(&bytes) => {
                    self.ed.notice = Some(match self.playback.use_sounds(Some((name.clone(), bytes))) {
                        Ok(()) => format!("Playing with the sounds of {name}."),
                        Err(e) => format!("Couldn't open {name}. {e}"),
                    });
                }
                Reply::Opened { name, bytes } => match files::read(&bytes) {
                    Ok((s, lost)) => {
                        self.load(s);
                        if !lost.is_empty() {
                            self.dialog = Dialog::Lost(lost);
                        }
                    }
                    Err(e) => self.ed.notice = Some(format!("Couldn't open {name}. {e}")),
                },
                #[cfg(not(target_arch = "wasm32"))]
                Reply::Kept(id) => {
                    // Reading the open one again would lose what was just written.
                    if self.place.as_ref().is_none_or(|p| p.0 != id) {
                        self.shelf.get(&id);
                        self.look_at_shelf();
                    }
                }
                Reply::Notice(n) => self.ed.notice = Some(n),
            }
        }
    }

    /// Puts the open score on the shelf if it has changed.
    fn keep(&mut self) {
        if self.stored == self.ed.doc.saved() || !self.shelf.works() {
            return;
        }
        self.stored = self.ed.doc.saved();
        let s = self.ed.score();
        let title = &s.header.title;
        let renamed = self.place.as_ref().is_none_or(|p| p.1 != *title);
        let id = self.shelf.put(self.place.as_ref().map(|p| &p.0[..]), renamed.then_some(title), to_json(s));
        self.place = id.map(|id| (id, title.clone()));
        self.look_at_shelf();
    }

    /// Takes in what the shelf has to say.
    fn look_at_shelf(&mut self) {
        for e in self.shelf.events() {
            match e {
                shelf::Event::Listed(l) => {
                    if let Dialog::Shelf { all, .. } = &mut self.dialog {
                        *all = Some(l);
                    }
                }
                shelf::Event::Opened { id, text } => match from_json(&text) {
                    Ok(s) => {
                        let title = s.header.title.clone();
                        self.load(s);
                        self.place = Some((id, title));
                        self.stored = self.ed.doc.saved();
                    }
                    Err(e) => self.ed.notice = Some(format!("Couldn't open the score. {e}")),
                },
                shelf::Event::Versions(l) => {
                    if let Dialog::Versions(all) = &mut self.dialog {
                        *all = Some(l);
                    }
                }
                shelf::Event::Version { at, text, copy } => match from_json(&text) {
                    Ok(s) => self.go_back(s, at, copy),
                    Err(e) => self.ed.notice = Some(format!("Couldn't open that version. {e}")),
                },
                shelf::Event::Kept => {
                    self.trouble = None;
                    self.moving = false;
                }
                shelf::Event::Trouble(t) => self.ed.notice = Some(t),
                shelf::Event::NotKept(t) => {
                    // To be tried again with the next automatic saving.
                    self.stored = UNSAVED;
                    if self.trouble.as_ref() != Some(&t) {
                        self.ed.notice = Some(t.clone());
                    }
                    self.trouble = Some(t);
                }
            }
        }
    }

    /// Goes on with an earlier version of the open score, or opens it as a score of its own.
    fn go_back(&mut self, mut score: Score, at: u64, copy: bool) {
        let now = Shelf::now();
        let when = shelf::ago(at, now);
        let place = self.place.clone().filter(|_| !copy);
        if let Some((id, _)) = &place {
            self.shelf.keep_version(id, now, &to_json(self.ed.score()));
        } else {
            score.header.title = format!("{} copy", shelf::title(&score));
        }
        self.load(score);
        self.place = place;
        self.ed.notice = Some(if copy {
            format!("This is a copy from {when}. The other is in My scores.")
        } else {
            format!("The score is as it was {when}. What you had is the newest of the earlier versions.")
        });
    }

    /// Returns whether the list is to stay open.
    fn versions(&mut self, ui: &mut Ui, all: Option<&[u64]>) -> bool {
        let mut open = true;
        match all {
            None => drop(ui.label("Looking…")),
            Some([]) => drop(ui.label("There are none yet. They are kept while you change the score, every ten minutes at most, and rarer the older they are.")),
            Some(all) => {
                ui.label(RichText::new("What you have now is kept too if you go back.").color(theme::FAINT));
                let height = ui.ctx().content_rect().height() * 0.5;
                ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
                    for at in all {
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                // Clear of the scroll bar.
                                ui.add_space(6.0);
                                let copy = ui.button("Open a copy").clicked();
                                let when = Button::new(shelf::ago(*at, Shelf::now())).right_text("").min_size(vec2(ui.available_width(), 0.0));
                                let back = ui.add(when).on_hover_text("Go back to this one").clicked();
                                if let Some((id, _)) = self.place.as_ref().filter(|_| copy || back) {
                                    self.shelf.get_version(id, *at, copy);
                                    open = false;
                                }
                            });
                        });
                    }
                });
            }
        }
        ui.add_space(8.0);
        open && !ui.button("Close").clicked()
    }

    /// Leaves the open score for another without keeping it.
    fn leave(&mut self) {
        self.place = None;
        self.stored = self.ed.doc.saved();
        self.load(demo());
        self.stored = self.ed.doc.saved();
    }

    /// Starts recording, or ends it and writes down what was played.
    fn record(&mut self) {
        if self.take.is_some() {
            return self.end_recording();
        }
        let place = self.ed.recording_place().filter(|_| !self.ed.is_condensed());
        let Some((staff, voice, first)) = place else {
            self.ed.notice = Some("Select the measure to record from first.".into());
            return;
        };
        let take = Take::new(self.ed.score(), staff, voice, first);
        self.playback.record(&self.ed, &take);
        self.take = Some(take);
        self.canvas.follow = true;
    }

    fn end_recording(&mut self) {
        let Some(take) = self.take.take() else { return };
        self.playback.stop();
        self.pressed = None;
        let (staff, voice, first) = (take.staff, take.voice, take.first);
        let struck = take.finish(take::now());
        if !self.ed.write_take(staff, voice, first, &struck, self.shortest) {
            self.ed.notice = Some("Nothing was played, so nothing was written.".into());
        }
    }

    /// To be called every frame, once it is known where playing has got to.
    fn recording(&mut self) {
        let Some(take) = &mut self.take else { return };
        if let Some(h) = self.playback.heard() {
            take.heard(h);
        }
        if !self.playback.is_playing() || self.playback.is_full() {
            self.end_recording();
        }
    }

    /// A key of any keyboard while recording.
    fn play_key(&mut self, when: f64, key: u8, down: bool) {
        let Some(take) = &mut self.take else { return };
        take.key(when, key, down);
        let measure = self.playback.playhead().map_or(take.first, |p| p.measure).min(self.ed.score().measures.len() - 1);
        if !down {
            // What is struck rings on.
            if !self.ed.score().parts[take.staff.part].at(measure).is_kit() {
                self.playback.let_go(key);
            }
            return;
        }
        let loc = Loc { staff: take.staff, measure, voice: take.voice, at: Frac::ZERO };
        if let Some(pitch) = self.ed.key_pitch(take.staff, measure, key) {
            self.playback.press(&self.ed, loc, key, pitch);
        }
    }

    /// Writes or plays what is pressed on MIDI keyboards.
    fn keys(&mut self, ctx: &egui::Context) {
        for (when, e) in self.keyboards.events() {
            match e {
                keyboards::Event::Down(k) if self.take.is_some() => self.play_key(when, k, true),
                keyboards::Event::Up(k) if self.take.is_some() => self.play_key(when, k, false),
                keyboards::Event::Gone | keyboards::Event::AllUp if self.take.is_some() => {
                    if let Some(t) = &mut self.take {
                        t.all_up(when);
                    }
                    self.playback.all_let_go();
                }
                keyboards::Event::Connected(name) => {
                    let how = if self.ed.writing { "" } else { " Choose Write to write with it." };
                    self.ed.notice = Some(format!("{name} is connected.{how}"));
                }
                keyboards::Event::Trouble(t) => {
                    self.ed.notice = Some(t);
                    self.keyboards.use_them(false, ctx);
                }
                keyboards::Event::Gone | keyboards::Event::AllUp => self.ed.keys_up(),
                keyboards::Event::Up(k) => self.ed.key_up(k),
                keyboards::Event::Down(_) if !matches!(self.dialog, Dialog::None) || self.ed.is_condensed() => {}
                keyboards::Event::Down(k) => {
                    self.ed.key_down(k);
                    self.canvas.reveal |= self.ed.writing;
                }
            }
        }
    }

    fn save_score(&self, ctx: &egui::Context) {
        let mut title = self.ed.score().header.title.trim().to_string();
        // The folder offered first is where the score itself is, under its own name.
        if cfg!(target_os = "ios") {
            title = if title.is_empty() { "Copy".into() } else { format!("{title} copy") };
        }
        let name = files::file_name(&title, files::EXTENSION);
        files::save(self.tx.clone(), ctx.clone(), name, to_json(self.ed.score()).into_bytes());
    }

    fn save_pdf(&mut self, ctx: &egui::Context) {
        let s = self.ed.score();
        let mut title = s.header.title.clone();
        if self.ed.is_condensed() {
            title = if title.is_empty() { "Condensed score".into() } else { format!("{title} - Condensed score") };
        } else if let [part] = self.ed.view.parts[..] {
            let name = &s.parts[part].instrument.name;
            title = if title.is_empty() { name.clone() } else { format!("{title} - {name}") };
        }
        let bytes = self.ed.pdf();
        files::save(self.tx.clone(), ctx.clone(), files::file_name(&title, "pdf"), bytes);
    }

    /// Every part, in one PDF or in one for each.
    fn save_parts(&mut self, ctx: &egui::Context, together: bool) {
        let title = self.ed.score().header.title.trim().to_string();
        let name = if title.is_empty() { "Parts".into() } else { format!("{title} - Parts") };
        if together {
            return files::save(self.tx.clone(), ctx.clone(), files::file_name(&name, "pdf"), self.ed.pdf_of_parts());
        }
        let all = self.ed.pdfs().into_iter().map(|(name, bytes)| (files::file_name(&name, "pdf"), bytes)).collect();
        match interchange::zip(all) {
            Ok(bytes) => files::save(self.tx.clone(), ctx.clone(), files::file_name(&name, "zip"), bytes),
            Err(e) => self.ed.notice = Some(format!("Couldn't export the parts: {e}.")),
        }
    }

    fn top_bar(&mut self, ui: &mut Ui) {
        let phone = ui.available_width() < PHONE;
        // A phone on its side has room for little more.
        let wide = ui.available_width() >= 800.0;
        ui.horizontal_centered(|ui| {
            ui.menu_button(RichText::new("☰").size(20.0), |ui| tall(ui, |ui| self.file_menu(ui))).response.named("Score menu");
            self.play_button(ui);
            if !phone {
                ui.menu_button("⏷", |ui| self.sound_menu(ui)).response.named("How to play it");
                let title = &self.ed.score().header.title;
                let title = if title.is_empty() { "Untitled" } else { title };
                ui.add_space(4.0);
                let max = ui.available_width() - 640.0;
                if max > 40.0 {
                    ui.scope(|ui| {
                        ui.set_max_width(max);
                        ui.add(egui::Label::new(RichText::new(title).font(theme::title_font(20.0))).truncate());
                    });
                }
            }
            ui.with_layout(Flow::right_to_left(Align::Center), |ui| {
                // Phones pinch instead; there is no room for buttons.
                if wide {
                    if tool(ui, "+", false, true).named("Zoom in").clicked() {
                        self.zoom(ui, 1.25);
                    }
                    if tool(ui, "−", false, true).named("Zoom out").clicked() {
                        self.zoom(ui, 0.8);
                    }
                }
                if tool(ui, "Fit", false, true).on_hover_text("Fit every staff in the window").clicked() {
                    self.fitted = false;
                    self.fit_whole = true;
                }
                if !phone {
                    ui.separator();
                    let concert = self.ed.view.concert;
                    let tip = "Show every instrument at sounding pitch";
                    if tool(ui, "Concert pitch", concert, true).on_hover_text(tip).clicked() {
                        self.ed.view.concert = !concert;
                    }
                    let pages = self.ed.paper == Paper::Pages;
                    if tool(ui, "Pages", pages, true).on_hover_text("Show pages as they will print").clicked() {
                        self.set_paper(if pages { Paper::Scroll } else { Paper::Pages });
                    }
                }
                self.view_menu(ui);
                ui.separator();
                let (undo, redo) = (self.ed.doc.can_undo(), self.ed.doc.can_redo());
                if tool(ui, "⟳", false, redo).named("Redo").clicked() {
                    self.ed.redo();
                }
                if tool(ui, "⟲", false, undo).named("Undo").clicked() {
                    self.ed.undo();
                }
            });
        });
    }

    fn play_button(&mut self, ui: &mut Ui) {
        let on = self.playback.is_playing();
        let recording = self.take.is_some();
        let name = if recording { "Stop recording" } else if on { "Pause" } else { "Play" };
        let (rect, r) = ui.allocate_exact_size(vec2(TOUCH, TOUCH), Sense::click());
        r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, name));
        let fill = if recording { theme::RECORDING } else if on { theme::PLAYING } else { ui.style().interact(&r).weak_bg_fill };
        let ring = if r.has_focus() { (2.0, Color32::WHITE) } else { (0.0, fill) };
        ui.painter().rect(rect, 8.0, fill, ring, egui::StrokeKind::Inside);
        let c = rect.center();
        if self.playback.is_waiting() {
            egui::Spinner::new().color(theme::TEXT).paint_at(ui, egui::Rect::from_center_size(c, vec2(20.0, 20.0)));
        } else if recording {
            ui.painter().rect_filled(egui::Rect::from_center_size(c, vec2(15.0, 15.0)), 2.0, theme::TEXT);
        } else if on {
            for x in [-4.5, 4.5] {
                ui.painter().rect_filled(egui::Rect::from_center_size(c + vec2(x, 0.0), vec2(5.0, 17.0)), 1.0, theme::TEXT);
            }
        } else {
            let points = [vec2(-5.5, -9.0), vec2(9.0, 0.0), vec2(-5.5, 9.0)].map(|v| c + v).to_vec();
            ui.painter().add(Shape::convex_polygon(points, theme::TEXT, egui::Stroke::NONE));
        }
        if r.on_hover_text(format!("{name} (space)")).clicked() {
            self.play_or_pause();
        }
    }

    fn play_or_pause(&mut self) {
        if self.take.is_some() {
            return self.end_recording();
        }
        self.playback.toggle(&self.ed);
        self.canvas.follow = true;
    }

    fn sound_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(250.0);
        if ui.button("Play from the beginning").clicked() {
            self.playback.restart(&self.ed);
            self.canvas.follow = true;
            ui.close();
        }
        ui.horizontal(|ui| {
            ui.label("Speed");
            let mut percent = (self.playback.speed() * 100.0).round();
            let slider = egui::Slider::new(&mut percent, 25.0..=200.0).step_by(5.0).suffix(" %");
            if ui.add(slider).changed() {
                self.playback.set_speed(percent / 100.0);
            }
        });
        let mut clicks = self.playback.metronome();
        if ui.checkbox(&mut clicks, "Metronome").changed() {
            self.playback.set_metronome(clicks);
        }
        ui.checkbox(&mut self.playback.counts_in, "Count a measure first");
        ui.checkbox(&mut self.playback.loops, "Loop what is selected").on_hover_text("Play the selected measures or notes over and over");
        let part = self.ed.view.parts.len() < self.ed.score().parts.len();
        ui.add_enabled(part, egui::Checkbox::new(&mut self.playback.only_shown, "Only the part shown"));
        let score = self.ed.score();
        let silent = (0..score.parts.len()).filter(|p| score.gain(*p) == 0.0).count();
        if ui.button(if silent == 0 { "Mixer…".into() } else { format!("Mixer… ({silent} silent)") }).clicked() {
            self.dialog = Dialog::Mixer;
            ui.close();
        }
        ui.separator();
        let recording = self.take.is_some();
        let tip = "Counts a measure, then writes down what you play on a MIDI keyboard or the piano below, from the measure selected on (shift+space)";
        if ui.button(if recording { "Stop recording" } else { "Record what you play" }).on_hover_text(tip).clicked() {
            self.record();
            ui.close();
        }
        ui.horizontal(|ui| {
            ui.label("Shortest note");
            for (b, name) in [(Base::Eighth, "1/8"), (Base::N16, "1/16"), (Base::N32, "1/32")] {
                ui.selectable_value(&mut self.shortest, b, name);
            }
        })
        .response
        .on_hover_text("What you play is written with no shorter notes than this, but for triplets");
        ui.separator();
        ui.checkbox(&mut self.playback.hears, "Hear notes as you write");
        if Keyboards::possible() {
            let mut used = self.keyboards.used();
            if ui.checkbox(&mut used, "Use MIDI keyboards").on_hover_text("Choose Write, then play. Keys held together make a chord.").changed() {
                self.keyboards.use_them(used, ui.ctx());
                self.ed.keys_up();
            }
        }
        ui.separator();
        let tip = "Any SoundFont file (.sf2 or .sf3) will do, until the app is closed";
        if ui.button("Use another SoundFont…").on_hover_text(tip).clicked() {
            files::open_sounds(self.tx.clone(), ui.ctx().clone());
            ui.close();
        }
        if let Some(name) = self.playback.borrowed.clone() {
            ui.label(RichText::new(format!("Now using {name}")).small().color(theme::FAINT));
            if ui.button("Back to Fullscore's own sounds").clicked() {
                let _ = self.playback.use_sounds(None);
                ui.close();
            }
        }
    }

    fn set_paper(&mut self, p: Paper) {
        if self.ed.is_condensed() {
            self.ed.show_part(None);
        }
        self.ed.paper = p;
        self.fitted = false;
    }

    fn zoom(&mut self, ui: &Ui, by: f32) {
        let r = ui.ctx().content_rect();
        self.canvas.zoom_by(by, r.center(), r);
    }

    fn view_menu(&mut self, ui: &mut Ui) {
        let s = self.ed.score();
        let (long, short) = match self.ed.view.parts[..] {
            _ if self.ed.is_condensed() => ("Condensed score", "Condensed"),
            [p] => (&s.parts[p].instrument.name[..], &s.parts[p].instrument.short[..]),
            _ => ("Full score", "Score"),
        };
        // Undo, redo and what is between need room too.
        let width = |t: &str| egui::WidgetText::from(format!("{t} ⏷")).into_galley(ui, None, f32::INFINITY, egui::TextStyle::Button).size().x;
        let room = ui.available_width() - 2.0 * (TOUCH + ui.spacing().button_padding.x) - 5.0 * ui.spacing().item_spacing.x;
        let label = if width(long) > room && !short.is_empty() { short } else { long }.to_string();
        let names: Vec<(Family, String)> =
            s.parts.iter().map(|p| (p.instrument.family, p.instrument.name.clone())).collect();
        let (whole, condensed, pairs) = (self.ed.view.parts.len() != 1, self.ed.is_condensed(), !s.pairs().is_empty());
        // Even when nobody is left who does.
        let chosen = s.parts.iter().any(|p| p.shares.is_some());
        ui.menu_button(format!("{label} ⏷"), |ui| {
            ui.set_min_width(220.0);
            if ui.selectable_label(whole && !condensed, "Full score").clicked() {
                self.show_part(None);
                ui.close();
            }
            let tip = "For a conductor, with pairs of winds and brass on one staff";
            if pairs && ui.selectable_label(condensed, "Condensed score").on_hover_text(tip).clicked() && !condensed {
                if self.take.is_some() {
                    self.end_recording();
                }
                self.ed.show_condensed();
                self.fitted = false;
                ui.close();
            }
            if (pairs || chosen) && ui.button("Who shares a staff…").on_hover_text("In the condensed score").clicked() {
                self.dialog = Dialog::Sharing;
                ui.close();
            }
            ScrollArea::vertical().max_height(ui.ctx().content_rect().height() * 0.6).show(ui, |ui| {
                let mut family = None;
                for (i, (f, name)) in names.iter().enumerate() {
                    if family != Some(*f) {
                        family = Some(*f);
                        ui.add_space(4.0);
                        ui.label(RichText::new(f.name()).small().color(theme::FAINT));
                    }
                    if ui.selectable_label(self.ed.view.parts == [i], name).clicked() {
                        self.show_part(Some(i));
                        ui.close();
                    }
                }
            });
        })
        .response
        .on_hover_text("Choose the score or one player's part");
    }

    fn show_part(&mut self, part: Option<usize>) {
        self.ed.show_part(part);
        self.fitted = false;
    }

    fn file_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(230.0);
        let ctx = ui.ctx().clone();
        if self.shelf.works() && ui.button("My scores…").clicked() {
            self.keep();
            self.shelf.list();
            self.dialog = Dialog::Shelf { all: None, deleting: None };
        }
        if ui.button("New score…").clicked() {
            self.dialog = Dialog::New(NewScore::default());
        }
        if self.shelf.works() && ui.button("Duplicate this score").clicked() {
            let mut copy = self.ed.score().clone();
            copy.header.title = format!("{} copy", shelf::title(&copy));
            self.load(copy);
            self.ed.notice = Some("This is the copy now. The other is in My scores.".into());
        }
        let tip = "How it was before, today and on other days";
        if let Some((id, _)) = self.place.as_ref().filter(|_| self.shelf.works())
            && ui.button("Earlier versions…").on_hover_text(tip).clicked()
        {
            self.shelf.list_versions(id);
            self.dialog = Dialog::Versions(None);
        }
        ui.separator();
        if ui.button("Open a file…").clicked() {
            files::open(self.tx.clone(), ctx.clone());
        }
        if ui.button("Save a copy…").clicked() {
            self.save_score(&ctx);
        }
        ui.separator();
        let what = if self.ed.is_condensed() { "Export this score as PDF…" } else if self.ed.view.parts.len() == 1 { "Export this part as PDF…" } else { "Export score as PDF…" };
        if ui.button(what).clicked() {
            self.save_pdf(&ctx);
        }
        if self.ed.score().parts.len() > 1 {
            ui.menu_button("Export every part", |ui| {
                let tip = "The score and each part, transposed for whoever plays it";
                if ui.button("A PDF for each, in a zip file…").on_hover_text(tip).clicked() {
                    self.save_parts(&ctx, false);
                    ui.close();
                }
                let tip = "Each part starts on a right-hand page, for printing on both sides";
                if ui.button("All in one PDF, to print…").on_hover_text(tip).clicked() {
                    self.save_parts(&ctx, true);
                    ui.close();
                }
            });
        }
        if ui.button("Export MusicXML…").on_hover_text("For MuseScore, Finale, Sibelius and Dorico").clicked() {
            let s = self.ed.score();
            let name = files::file_name(&s.header.title, "musicxml");
            files::save(self.tx.clone(), ctx.clone(), name, interchange::to_musicxml(s).into_bytes());
        }
        if ui.button("Export MIDI…").on_hover_text("For sequencers such as Logic, Cubase and GarageBand").clicked() {
            let s = self.ed.score();
            files::save(self.tx.clone(), ctx.clone(), files::file_name(&s.header.title, "mid"), interchange::to_midi(s));
        }
        if ui.button("Export the sound…").on_hover_text("As a WAV or FLAC file, to send or to practise with").clicked() {
            self.playback.stop();
            self.dialog = Dialog::Audio(Recording::new(self.ed.score(), &self.ed.view.parts));
        }
        ui.separator();
        if ui.button("Go to…").on_hover_text("A measure or rehearsal mark (Ctrl or ⌘ and G)").clicked() {
            self.dialog = Dialog::GoTo(String::new());
        }
        if ui.button("Title and composer…").clicked() {
            self.dialog = Dialog::Header(self.ed.score().header.clone());
        }
        if ui.button("Instruments…").clicked() {
            self.dialog = Dialog::Instruments(Players::default());
        }
        // On a phone these have no room in the bar.
        if ui.ctx().content_rect().width() < PHONE {
            ui.menu_button("Playing", |ui| self.sound_menu(ui));
        }
        let mut concert = self.ed.view.concert;
        if ui.checkbox(&mut concert, "Concert pitch").changed() {
            self.ed.view.concert = concert;
        }
        let mut pages = self.ed.paper == Paper::Pages;
        if ui.checkbox(&mut pages, "Show pages").changed() {
            self.set_paper(if pages { Paper::Pages } else { Paper::Scroll });
        }
        if ui.button("Page setup…").on_hover_text("Paper and staff size").clicked() {
            let part = self.ed.view.part();
            self.dialog = Dialog::Pages { part, pages: self.ed.score().pages(part), all: false };
        }
        let mut style = self.ed.score().style;
        let tip = "On pages and in the PDF, leave out instruments that rest for a whole system. The first system shows them all.";
        if ui.checkbox(&mut style.hide_empty, "Hide empty staves").on_hover_text(tip).changed() {
            self.ed.edit(|t| t.set_style(style));
            if self.ed.paper == Paper::Scroll {
                let how = if style.hide_empty { "leave out" } else { "show" };
                self.ed.notice = Some(format!("Pages and the PDF now {how} empty staves."));
            }
        }
        let tip = "Show an accidental also on notes that were altered another way in the measure before, or in another octave.";
        if ui.checkbox(&mut style.remind, "Reminder accidentals").on_hover_text(tip).changed() {
            self.ed.edit(|t| t.set_style(style));
        }
        let tip = "Red for notes the instrument doesn't have, and amber for those that only some players or instruments do. They are never printed so.";
        ui.checkbox(&mut self.canvas.ranges, "Color notes out of range").on_hover_text(tip);
        ui.separator();
        if ui.button("Open the demonstration score").clicked() {
            self.load(demo());
            self.stored = self.ed.doc.saved();
        }
    }

    fn glyph(&mut self, ui: &mut Ui, ch: char, em: f32, on: bool, enabled: bool, name: &str) -> Response {
        self.glyphs(ui, &[ch], em, on, enabled, name)
    }

    /// A button with signs side by side.
    fn glyphs(&mut self, ui: &mut Ui, chs: &[char], em: f32, on: bool, enabled: bool, name: &str) -> Response {
        icon_button(ui, &mut self.canvas.painter, chs, em, on, enabled, name)
    }

    fn note_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let writing = self.ed.writing;
            let label = RichText::new(if writing { "Writing" } else { "Write" }).strong();
            let write = ui.add_sized([84.0, TOUCH], Button::new(label).selected(writing));
            if write.on_hover_text("Touch the staff to add notes (N)").clicked() {
                if writing { self.ed.stop_writing() } else { self.ed.start_writing() }
            }
            // On a phone the far end is out of sight, and these are the quickest way to write drums.
            let kit = self.ed.on_kit();
            if kit {
                self.panel_button(ui, "Drums", "Show its sounds by name");
            }
            ui.separator();
            for (base, ch, name) in [
                (Base::Whole, '\u{ECA2}', "Whole note (7)"),
                (Base::Half, '\u{ECA3}', "Half note (6)"),
                (Base::Quarter, '\u{ECA5}', "Quarter note (5)"),
                (Base::Eighth, '\u{ECA7}', "Eighth note (4)"),
                (Base::N16, '\u{ECA9}', "Sixteenth note (3)"),
                (Base::N32, '\u{ECAB}', "Thirty-second note (2)"),
                (Base::N64, '\u{ECAD}', "Sixty-fourth note (1)"),
            ] {
                if self.glyph(ui, ch, 30.0, self.ed.shown_dur().base == base, true, name).clicked() {
                    self.ed.set_base(base);
                }
            }
            ui.separator();
            if self.glyph(ui, '\u{E1E7}', 52.0, self.ed.shown_dur().dots > 0, self.ed.shown_dur().base < Base::N64, "Dotted (.)").clicked() {
                self.ed.toggle_dot();
            }
            self.tuplet_buttons(ui);
            if self.glyph(ui, '\u{E4E5}', 34.0, self.ed.rest, true, "Rest (0)").clicked() {
                if writing { self.ed.rest = !self.ed.rest } else { self.ed.delete() }
            }
            ui.separator();
            for (alter, ch, name) in [
                (-1, '\u{E260}', "Flat (-)"),
                (0, '\u{E261}', "Natural"),
                (1, '\u{E262}', "Sharp (+)"),
            ] {
                let on = self.ed.accidental == Some(alter);
                if self.glyph(ui, ch, 38.0, on, !self.ed.on_kit() && (writing || self.ed.has_selection()), name).clicked() {
                    self.ed.accidental(alter);
                }
            }
            let reminder = self.ed.reminder().filter(|_| !writing);
            ui.add_enabled_ui(reminder.is_some(), |ui| ui.menu_button("⏷", |ui| {
                for (r, name) in [
                    (Reminder::None, "Accidental only if needed"),
                    (Reminder::Shown, "Always show it"),
                    (Reminder::Bracketed, "Show it in parentheses"),
                ] {
                    if ui.selectable_label(reminder == Some(r), name).clicked() {
                        self.ed.set_reminder(r);
                        ui.close();
                    }
                }
            }).response.named("Accidentals as reminders"));
            ui.separator();
            if tool(ui, "Chord", self.ed.chord, writing).on_hover_text("Add notes to the chord instead of moving on").clicked() {
                self.ed.chord = !self.ed.chord;
            }
            if tool(ui, "Grace", self.ed.grace, writing).on_hover_text("Write grace notes beside the notes already there (/)").clicked() {
                self.ed.toggle_grace();
            }
            // The third and fourth are seldom wanted, and only seen while in use.
            let now = self.ed.cursor.voice;
            for v in (0..VOICES).filter(|v| *v < 2 || *v == now) {
                let on = now == v;
                let b = Button::new((v + 1).to_string()).selected(on).min_size(vec2(TOUCH, TOUCH));
                let b = if on { b.fill(theme::voice(v)) } else { b };
                if ui.add(b).on_hover_text(format!("Voice {}", v + 1)).clicked() {
                    self.ed.set_voice(v);
                }
            }
            let more = ui.menu_button("⏷", |ui| {
                for v in 0..VOICES {
                    let stems = if v % 2 == 0 { "up" } else { "down" };
                    if ui.selectable_label(now == v, format!("Voice {}, stems {stems}", v + 1)).clicked() {
                        self.ed.set_voice(v);
                        ui.close();
                    }
                }
            });
            more.response.named("More voices");
            if !kit {
                self.panel_button(ui, "Piano", "Show a keyboard");
            }
        });
    }

    /// One button for the tuplet last used, and a menu of others.
    fn tuplet_buttons(&mut self, ui: &mut Ui) {
        let says = |t: Tuplet| format!("{} in the time of {}", t.actual, t.normal);
        let now = self.ed.dur.tuplet;
        let shown = now.unwrap_or(self.ed.tuplet);
        let digits: Vec<char> = shown.actual.to_string().bytes().filter_map(|b| char::from_u32(0xE880 + u32::from(b - b'0'))).collect();
        if self.glyphs(ui, &digits, 46.0, now.is_some(), true, &format!("Tuplet: {}", says(shown))).clicked() {
            self.ed.toggle_tuplet();
        }
        // Counting up must not close it.
        let stay = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let menu = MenuButton::new("⏷").config(stay);
        menu.ui(ui, |ui| tall(ui, |ui| {
            let mut pick = None;
            for t in [3, 5, 6, 7, 9, 2, 4].map(Tuplet::usual) {
                if ui.selectable_label(now == Some(t), says(t)).clicked() {
                    pick = Some(t);
                }
            }
            ui.separator();
            let odd = &mut self.odd;
            for (label, n, least) in [("Notes", &mut odd.actual, 2), ("In the time of", &mut odd.normal, 1)] {
                ui.horizontal(|ui| {
                    ui.add_sized([110.0, TOUCH], egui::Label::new(label));
                    if tool(ui, "–", false, *n > least).named(&format!("{label}: fewer")).clicked() {
                        *n -= 1;
                    }
                    ui.add_sized([28.0, TOUCH], egui::Label::new(n.to_string()));
                    if tool(ui, "+", false, *n < 32).named(&format!("{label}: more")).clicked() {
                        *n += 1;
                    }
                });
            }
            if ui.add_enabled(odd.actual != odd.normal, Button::new(format!("Use {}", says(*odd)))).clicked() {
                pick = Some(*odd);
            }
            if let Some(t) = pick {
                self.ed.set_tuplet(Some(t));
                ui.close();
            }
            ui.separator();
            for (twice, name) in [(true, "Notes twice as long"), (false, "Notes half as long")] {
                if ui.add_enabled(!self.ed.events().is_empty(), Button::new(name)).on_hover_text("Writes what is selected again from the same place").clicked() {
                    self.ed.stretch(twice);
                    ui.close();
                }
            }
        })).0.named("Other tuplets and lengths");
    }

    fn panel_button(&mut self, ui: &mut Ui, name: &str, what: &str) {
        if tool(ui, name, self.piano, true).on_hover_text(what).clicked() {
            self.piano = !self.piano;
            if self.piano && !self.ed.writing {
                self.ed.start_writing();
            }
        }
    }

    fn mark_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let any = self.ed.has_selection();
            if tool(ui, "Extend", self.ed.extend, any).on_hover_text("Tap again to select up to there (Shift-click)").clicked() {
                self.ed.extend = !self.ed.extend;
            }
            if tool(ui, "Delete", false, any).clicked() {
                self.ed.delete();
            }
            if tool(ui, "Cut", false, any).clicked() {
                self.ed.cut();
            }
            if tool(ui, "Copy", false, any).clicked() {
                self.ed.copy();
            }
            if tool(ui, "Paste", false, (any || self.ed.writing) && self.ed.can_paste()).clicked() {
                self.ed.paste();
            }
            let tip = "Paste measures with a share for each staff selected: chords go to several players, highest first, and several lines onto fewer staves";
            if tool(ui, "Share out", false, self.ed.can_share_out()).on_hover_text(tip).clicked() {
                self.ed.share_out();
            }
            if tool(ui, "Repeat", false, any).on_hover_text("Write what is selected again, right after it (R)").clicked() {
                self.ed.repeat();
            }
            ui.separator();
            if tool(ui, "⏶", false, any).on_hover_text("Up a step").clicked() {
                self.ed.step(1);
            }
            if tool(ui, "⏷", false, any).on_hover_text("Down a step").clicked() {
                self.ed.step(-1);
            }
            if tool(ui, "Oct ⏶", false, any).on_hover_text("Up an octave").clicked() {
                self.ed.octave(1);
            }
            if tool(ui, "Oct ⏷", false, any).on_hover_text("Down an octave").clicked() {
                self.ed.octave(-1);
            }
            ui.menu_button("Transpose ⏷", |ui| {
                ui.set_min_width(230.0);
                let tip = "The other name of the same note, as A♭ for G♯ (J)";
                if ui.add_enabled(any, Button::new("Respell")).on_hover_text(tip).clicked() {
                    self.ed.respell();
                    ui.close();
                }
                ui.separator();
                for (name, way) in [("Up a", 1), ("Down a", -1)] {
                    ui.add_enabled_ui(any, |ui| {
                        ui.menu_button(name, |ui| {
                            tall(ui, |ui| {
                                for (by, name) in Interval::NAMED {
                                    if ui.button(name.to_lowercase()).clicked() {
                                        self.ed.transpose(if way > 0 { by } else { by.inverse() });
                                        ui.close();
                                    }
                                }
                            });
                        });
                    });
                }
                ui.separator();
                if ui.button("The whole score…").clicked() {
                    self.dialog = Dialog::Transpose { by: 1, up: true };
                    ui.close();
                }
            });
            if self.ed.is_moved()
                && tool(ui, "Put back", false, true).on_hover_text("Where it would be if it had not been moved by hand").clicked()
            {
                self.ed.put_back();
            }
            ui.separator();
            if tool(ui, "Tie", false, any).on_hover_text("Tie to the next note (T)").clicked() {
                self.ed.tie();
            }
            if tool(ui, "Slur", false, any).on_hover_text("Slur the selected notes (S). To slur to another staff or voice, choose a note, Extend, and the other note.").clicked() {
                self.ed.slur();
            }
            ui.add_enabled_ui(any, |ui| ui.menu_button("Stems ⏷", |ui| {
                ui.set_min_width(230.0);
                if ui.button("Flip the stem").on_hover_text("Point it the other way, or back (X)").clicked() {
                    self.ed.flip();
                    ui.close();
                }
                ui.separator();
                if self.ed.can_cross() {
                    for (down, name, key) in [(-1, "Write on the staff above", "↑"), (1, "Write on the staff below", "↓")] {
                        let hint = format!("In the same voice and under the same beam (Ctrl or ⌘, Shift and {key})");
                        if ui.button(name).on_hover_text(hint).clicked() {
                            self.ed.cross(down);
                            ui.close();
                        }
                    }
                    ui.separator();
                }
                for (how, name) in [
                    (Beaming::Together, "Beam together"),
                    (Beaming::Apart, "Not beamed to the note before"),
                    (Beaming::Usual, "Beamed as usual"),
                ] {
                    if ui.button(name).clicked() {
                        self.ed.beam(how);
                        ui.close();
                    }
                }
                ui.separator();
                let slurs = self.ed.slurs_here();
                let now = slurs.first().map(|s| self.ed.score().slur_shape(*s).way);
                for (way, name) in [(Some(Way::Up), "Slur over the notes"), (Some(Way::Down), "Slur under the notes"), (None, "Slur where it fits")] {
                    if ui.add_enabled(now.is_some(), Button::new(name).selected(now == Some(way))).clicked() {
                        self.ed.slur_side(way);
                        ui.close();
                    }
                }
            })).response.on_hover_text("Stems, beams, notes on the other staff and the sides of slurs");
            for (a, ch, name) in [
                (Articulation::Staccato, '\u{E4A2}', "Staccato"),
                (Articulation::Tenuto, '\u{E4A4}', "Tenuto"),
                (Articulation::Accent, '\u{E4A0}', "Accent"),
                (Articulation::Marcato, '\u{E4AC}', "Marcato"),
                (Articulation::Fermata, '\u{E4C0}', "Fermata"),
            ] {
                let em = if a == Articulation::Staccato { 60.0 } else { 46.0 };
                if self.glyph(ui, ch, em, false, any, name).clicked() {
                    self.ed.articulation(a);
                }
            }
            ui.add_enabled_ui(any, |ui| {
                // It stays open when a beat is chosen, and forgets it when closed.
                let stay = MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
                let (_, open) = MenuButton::new("Dynamics ⏷").config(stay).ui(ui, |ui| {
                    ui.set_max_width(TOUCH * 5.0 + 32.0);
                    // A long note can change on a later beat.
                    let beats = self.ed.beats_within();
                    let within = self.beat.filter(|b| beats.contains(b));
                    if !beats.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            for b in std::iter::once(None).chain(beats.into_iter().map(Some)) {
                                let place = b.map(|at| beat_name(self.ed.score(), Loc { at, ..self.ed.cursor }));
                                if ui.selectable_label(within == b, place.as_deref().unwrap_or("start")).clicked() {
                                    self.beat = b;
                                }
                            }
                        });
                    }
                    let now = self.ed.selected_dynamic().map(|d| d.1);
                    ui.horizontal_wrapped(|ui| {
                        for d in Dynamic::ALL {
                            if self.glyph(ui, engrave::dynamic_glyph(d), 34.0, now == Some(d), true, d.name()).clicked() {
                                self.ed.dynamic(Some(d), within);
                                ui.close();
                            }
                        }
                    });
                    if ui.button("No dynamic").clicked() {
                        self.ed.dynamic(None, within);
                        ui.close();
                    }
                    if let Some(above) = self.ed.side_selected()
                        && ui.selectable_label(above, "Above, for the upper voice").on_hover_text("Where two voices share the staff, only the one with stems up plays it").clicked()
                    {
                        self.ed.change_side();
                        ui.close();
                    }
                });
                if open.is_none() {
                    self.beat = None;
                }
            });
            for (shape, ch, name) in [
                (Hairpin::Crescendo, '\u{E53E}', "Crescendo (<)"),
                (Hairpin::Diminuendo, '\u{E53F}', "Diminuendo (>)"),
            ] {
                if self.glyph(ui, ch, 38.0, false, any, name).clicked() {
                    self.ed.hairpin(shape);
                }
            }
            ui.add_enabled_ui(any, |ui| {
                ui.menu_button("Text ⏷", |ui| tall(ui, |ui| self.words_menu(ui)));
                ui.menu_button("Ornaments ⏷", |ui| tall(ui, |ui| self.ornament_menu(ui)));
                self.finger_menu(ui);
                ui.menu_button("Tremolo ⏷", |ui| self.tremolo_menu(ui));
                ui.menu_button("Grace ⏷", |ui| self.grace_menu(ui));
            });
            ui.separator();
            ui.menu_button("Measure ⏷", |ui| tall(ui, |ui| self.measure_menu(ui)));
        });
    }

    /// Where words are typed, at the top so that no on-screen keyboard covers them.
    fn lyrics_bar(&mut self, ui: &mut Ui) {
        let (up, down, done, back) = ui.input_mut(|i| {
            let mut hit = |k| i.consume_key(egui::Modifiers::NONE, k);
            let turn = (hit(egui::Key::ArrowUp), hit(egui::Key::ArrowDown));
            (turn.0, turn.1, hit(egui::Key::Enter) || hit(egui::Key::Escape), i.key_pressed(egui::Key::Backspace))
        });
        let Some(s) = &mut self.ed.singing else { return };
        let (verse, was_empty) = (s.verse, s.text.is_empty());
        let (mut by, mut side, mut done) = (i8::from(down) - i8::from(up), None, done);
        let mut changed = false;
        ui.horizontal(|ui| {
            if tool(ui, "−", false, verse > 0).named("Verse before").clicked() {
                by = -1;
            }
            ui.label(format!("Verse {}", verse + 1));
            if tool(ui, "+", false, verse + 1 < MAX_VERSES).named("Next verse").clicked() {
                by = 1;
            }
            ui.with_layout(Flow::right_to_left(Align::Center), |ui| {
                done |= ui.add(Button::new(RichText::new("Done").strong()).fill(theme::ACCENT).min_size(vec2(TOUCH, TOUCH))).clicked();
                if tool(ui, "⏵", false, true).named("Next note").clicked() {
                    side = Some(false);
                }
                if tool(ui, "⏴", false, true).named("Note before").clicked() {
                    side = Some(true);
                }
                let id = egui::Id::unique("syllable");
                let edit = egui::TextEdit::singleline(&mut s.text).id(id).hint_text("Words").margin(vec2(10.0, 9.0));
                let mut out = edit.desired_width(f32::INFINITY).show(ui);
                out.response.response.clone().named("Words");
                changed = out.response.response.changed();
                if std::mem::take(&mut s.fresh) {
                    out.response.response.request_focus();
                    let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(s.text.chars().count()));
                    out.state.cursor.set_char_range(Some(all));
                    out.state.store(ui.ctx(), id);
                }
            });
        });
        ui.label(RichText::new("A space or a hyphen goes to the next note.  _ holds a word,  ~ joins two on one note.").small().color(theme::FAINT));
        if changed {
            self.ed.typed();
        } else if back && was_empty {
            side = Some(true);
        }
        if by != 0 {
            self.ed.sing_verse(by);
        }
        if let Some(back) = side {
            self.ed.sing_beside(back);
        }
        if done {
            self.ed.stop_singing();
        }
        if self.ed.singing.as_ref().is_some_and(|s| s.fresh) {
            self.canvas.reveal = true;
            ui.ctx().request_repaint();
        }
    }

    /// Where pages go on to a new line or page.
    fn turn_menu(&mut self, ui: &mut Ui, measure: usize) {
        let part = self.ed.view.part();
        let who = part.map_or("the full score".into(), |p| self.ed.score().parts[p].instrument.name.clone());
        ui.label(RichText::new(format!("After {}, for {who}", spoken(self.ed.score(), measure))).small().color(theme::FAINT));
        let now = self.ed.score().turn(part, measure);
        for (turn, name, says) in [(Turn::Line, "New line", "a new line"), (Turn::Page, "New page", "a new page")] {
            if ui.selectable_label(now == Some(turn), name).clicked() {
                let set = (now != Some(turn)).then_some(turn);
                self.ed.edit(|t| t.set_turn(part, measure, set));
                if set.is_some() && self.ed.paper == Paper::Scroll {
                    self.ed.notice = Some(format!("Pages and the PDF now start {says} after {}.", spoken(self.ed.score(), measure)));
                }
                ui.close();
            }
        }
    }

    fn cue_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(230.0);
        let (staff, span) = self.ed.cue_place();
        let s = self.ed.score();
        let who = s.parts[staff.part].at(span.start).name.clone();
        let now = span.clone().find_map(|m| s.staff_measure(staff, m).cue);
        let rests = span.clone().any(|m| s.staff_measure(staff, m).is_silent());
        let from = self.ed.cues_to_offer();
        let small = |text: String| RichText::new(text).small().color(theme::FAINT);
        let measures = if span.len() == 1 { spoken(s, span.start) } else { format!("measures {}–{}", s.measure_number(span.start), s.measure_number(span.end - 1)) };
        ui.label(small(format!("Show {who}, in {measures}, what another plays")));
        if !rests {
            ui.label("Select measures where they rest.");
        } else if from.is_empty() {
            ui.label("Nobody else plays there.");
        }
        for (id, name) in from.into_iter().filter(|_| rests) {
            if ui.selectable_label(now == Some(id), name).clicked() {
                self.ed.edit(|t| t.set_cue(staff, span.clone(), Some(id)));
                if self.ed.view.part() != Some(staff.part) {
                    self.ed.notice = Some(format!("The cue is in the part for {who}, not in the score."));
                }
                ui.close();
            }
        }
        if now.is_some() {
            ui.separator();
            if ui.button("Remove the cue").clicked() {
                self.ed.edit(|t| t.set_cue(staff, span.clone(), None));
                ui.close();
            }
        }
    }

    fn chord_symbols(&mut self) {
        if let Some(at) = self.ed.chord_place() {
            self.dialog = Dialog::Chord { at, text: self.ed.chord_at(at) };
        }
    }

    fn edit_words(&mut self) {
        let (expression, text) = match self.ed.selected_words() {
            None if self.ed.line_words().is_some() => (true, self.ed.line_words().unwrap_or_default().to_string()),
            Some(DirectionKind::Expression(t)) => (true, t.clone()),
            Some(DirectionKind::Technique(t)) => (false, t.clone()),
            _ => (false, String::new()),
        };
        self.dialog = Dialog::Words { expression, text };
    }

    /// The tempo at a moment, or a new one.
    fn edit_tempo(&mut self, measure: usize, at: Frac) {
        let there = self.ed.score().measures[measure].paces().into_iter().filter(|t| t.at == at);
        let old = there.map(|t| t.kind).find_map(|p| if let Pace::Mark(t) = p { Some(t) } else { None });
        let t = old.unwrap_or(Tempo { text: String::new(), quarters: 100.0 });
        self.dialog = Dialog::Tempo { measure, at, text: t.text, quarters: t.quarters };
    }

    /// The change of tempo at a moment, or a new one of some length.
    fn edit_pace(&mut self, measure: usize, at: Frac, len: Frac) {
        let (mut text, mut way, mut to, mut old) = ("rit.".to_string(), PaceWords::Slower, None, None);
        for p in self.ed.score().measures[measure].paces().into_iter().filter(|t| t.at == at) {
            match p.kind {
                Pace::Back(t) => (text, way, old) = (t, PaceWords::Back, Some(len)),
                Pace::Gradual(g) => (text, way, to, old) = (g.text, if g.faster { PaceWords::Faster } else { PaceWords::Slower }, g.to, Some(g.len)),
                Pace::Mark(_) => {}
            }
        }
        // One that is there keeps its length.
        self.dialog = Dialog::Pace { measure, at, len: old.unwrap_or(len), text, way, to, old: old.is_some() };
    }

    fn edit_rehearsal(&mut self, measure: usize) {
        let text = self.ed.score().measures[measure].rehearsal.clone().unwrap_or_default();
        self.dialog = Dialog::Rehearsal { measure, text };
    }

    /// Lets what the selected mark says be changed, if it says anything.
    fn open_mark(&mut self) {
        match self.ed.selection {
            Selection::Heading(HeadingId { measure, heading }) => match heading {
                Heading::Rehearsal => self.edit_rehearsal(measure),
                Heading::Tempo => self.edit_tempo(measure, Frac::ZERO),
                Heading::Pace { at, .. } => {
                    let paces = self.ed.score().measures[measure].paces();
                    let mark = paces.iter().any(|t| Heading::of(t.at, &t.kind) == heading && matches!(t.kind, Pace::Mark(_)));
                    if mark { self.edit_tempo(measure, at) } else { self.edit_pace(measure, at, Frac::new(1, 1)) }
                }
                _ => {}
            },
            Selection::Direction(_) if self.ed.selected_words().is_some() || self.ed.line_words().is_some() => self.edit_words(),
            Selection::Direction(id) if matches!(self.ed.score().direction(id), Some(Direction { kind: DirectionKind::Chord(_), .. })) => self.chord_symbols(),
            _ => {}
        }
    }

    fn words_menu(&mut self, ui: &mut Ui) {
        ui.set_max_width(300.0);
        if ui.add_enabled(self.ed.can_sing(), Button::new("Lyrics…")).on_hover_text("Words under the notes (Ctrl+L)").clicked() {
            self.ed.sing();
            ui.close();
        }
        if ui.add_enabled(self.ed.chord_place().is_some(), Button::new("Chord symbols…")).on_hover_text("Over the staff (Ctrl+K)").clicked() {
            self.chord_symbols();
            ui.close();
        }
        if !self.ed.on_kit() {
            let now = self.ed.octave_selected();
            ui.label(RichText::new("Octave lines").small().color(theme::FAINT));
            ui.horizontal_wrapped(|ui| {
                for o in OCTAVES {
                    let way = format!("{} octave{} {} than written. The notes sound the same as before.", o.abs(), if o.abs() > 1 { "s" } else { "" }, if o > 0 { "higher" } else { "lower" });
                    if tool(ui, octave_name(o), now == Some(o), true).on_hover_text(way).clicked() {
                        self.ed.octave_line(o);
                        ui.close();
                    }
                }
            });
        }
        if self.ed.has_pedal() && ui.button("Pedal").on_hover_text("Held down from the first selected note to the end of the last").clicked() {
            self.ed.pedal();
            ui.close();
        }
        if ui.button(if self.ed.selected_words().is_some() || self.ed.line_words().is_some() { "Edit words…" } else { "Your own words…" }).clicked() {
            self.edit_words();
            ui.close();
        }
        let technique = |s: &str| DirectionKind::Technique(s.into());
        let expression = |s: &str| DirectionKind::Expression(s.into());
        let mut chosen = None;
        let mut group = |ui: &mut Ui, label: &str, words: &[&str], make: &dyn Fn(&str) -> DirectionKind, italic: bool| {
            ui.label(RichText::new(label).small().color(theme::FAINT));
            ui.horizontal_wrapped(|ui| {
                for w in words {
                    let text = if italic { RichText::new(*w).italics() } else { RichText::new(*w) };
                    if ui.add(egui::Button::new(text).min_size(vec2(TOUCH, TOUCH))).clicked() {
                        chosen = Some(make(w));
                    }
                }
            });
        };
        let strings = ["pizz.", "arco", "div.", "unis.", "con sord.", "senza sord.", "sul pont.", "sul tasto", "ord.", "col legno", "spicc."];
        group(ui, "Strings", &strings, &technique, false);
        group(ui, "Winds and brass", &["solo", "a2", "1.", "2.", "tutti", "mute", "open"], &technique, false);
        group(ui, "Expression", &["cresc.", "dim.", "dolce", "espr.", "cantabile", "legato", "marc.", "sub."], &expression, true);
        ui.horizontal_wrapped(|ui| {
            for (w, shape) in [("cresc.", Hairpin::Crescendo), ("dim.", Hairpin::Diminuendo)] {
                let text = RichText::new(format!("{w} – – –")).italics();
                let button = ui.add(egui::Button::new(text).min_size(vec2(TOUCH, TOUCH)));
                if button.on_hover_text("With dashes for as long as it goes on").clicked() {
                    self.ed.gradual(w, shape);
                    ui.close();
                }
            }
        });
        if let Some(w) = chosen {
            self.ed.words(w);
            ui.close();
        }
    }

    /// Stays open, so that one note after another can be given a finger.
    fn finger_menu(&mut self, ui: &mut Ui) {
        let now = self.ed.fingered();
        let finger = now.and_then(|n| n.finger);
        let config = egui::containers::menu::MenuConfig::new().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let button = egui::containers::menu::MenuButton::new("Fingers ⏷").config(config);
        ui.add_enabled_ui(now.is_some(), |ui| button.ui(ui, |ui| tall(ui, |ui| {
            ui.set_max_width(TOUCH * 4.0 + 40.0);
            ui.horizontal_wrapped(|ui| {
                for f in Finger::ALL {
                    let name = f.number().map_or("Thumb, as on a cello (Alt+6)".into(), |n| format!("Finger {n} (Alt+{n})"));
                    if self.glyph(ui, engrave::finger_glyph(f), 64.0, finger == Some(f), true, &name).clicked() {
                        self.ed.set_finger(Some(f));
                        self.canvas.reveal = true;
                    }
                }
            });
            if ui.add_enabled(finger.is_some(), Button::new("No finger")).clicked() {
                self.ed.set_finger(None);
            }
            ui.separator();
            ui.weak("Strings");
            ui.horizontal_wrapped(|ui| {
                for n in 1..=6 {
                    let on = now.is_some_and(|x| x.string == Some(n));
                    if let Some(ch) = engrave::string_glyph(n)
                        && self.glyph(ui, ch, 40.0, on, true, &format!("String {n}")).clicked()
                    {
                        self.ed.set_string(n);
                    }
                }
            });
        })));
    }

    fn ornament_menu(&mut self, ui: &mut Ui) {
        ui.set_max_width(TOUCH * 5.0 + 40.0);
        let now = self.ed.selected_ornament();
        let shown = self.ed.ornament_shown();
        ui.horizontal(|ui| {
            for kind in OrnamentKind::ALL {
                let on = shown == Some(kind);
                let em = if matches!(kind, OrnamentKind::ShortTrill | OrnamentKind::Mordent) { 34.0 } else { 42.0 };
                if self.glyph(ui, engrave::ornament_glyph(kind), em, on, true, kind.name()).clicked() {
                    self.ed.ornament(kind);
                    ui.close();
                }
            }
        });
        if let Some(o) = now {
            let mut line = o.line;
            if o.kind == OrnamentKind::Trill && ui.checkbox(&mut line, "Wavy line to the end of the note").clicked() {
                self.ed.ornament_line(line);
            }
            for (above, side) in [(true, "above"), (false, "below")] {
                if self.ed.on_kit() || !o.kind.uses(above) {
                    continue;
                }
                ui.label(RichText::new(format!("Note {side}")).small().color(theme::FAINT));
                ui.horizontal(|ui| {
                    if tool(ui, "As in key", o.alter(above).is_none(), true).clicked() {
                        self.ed.ornament_sign(above, None);
                    }
                    for (alter, name) in [(-1, "flat"), (0, "natural"), (1, "sharp")] {
                        let on = o.alter(above) == Some(alter);
                        let ch = engrave::accidental_glyph(alter);
                        if self.glyph(ui, ch, 34.0, on, true, &format!("Note {side}: {name}")).clicked() {
                            self.ed.ornament_sign(above, Some(alter));
                        }
                    }
                });
            }
        }
        ui.separator();
        let rows: [&[(Articulation, char, &str)]; 3] = [
            &[
                (Articulation::UpBow, '\u{E612}', "Up-bow"),
                (Articulation::DownBow, '\u{E610}', "Down-bow"),
                (Articulation::Harmonic, '\u{E614}', "Harmonic"),
                (Articulation::Snap, '\u{E631}', "Snap pizzicato"),
            ],
            &[
                (Articulation::Stopped, '\u{E5E5}', "Stopped or muted; for strings, plucked by the left hand"),
                (Articulation::Open, '\u{E5E7}', "Open"),
                (Articulation::Staccatissimo, '\u{E4A6}', "Staccatissimo"),
            ],
            &[
                (Articulation::ShortFermata, '\u{E4C4}', "Short fermata"),
                (Articulation::LongFermata, '\u{E4C6}', "Long fermata"),
                (Articulation::Breath, '\u{E4CE}', "Breath after the note"),
                (Articulation::Caesura, '\u{E4D1}', "Caesura after the note"),
            ],
        ];
        for row in rows {
            ui.horizontal(|ui| {
                for (a, ch, name) in row {
                    if self.glyph(ui, *ch, 42.0, false, true, name).clicked() {
                        self.ed.articulation(*a);
                        ui.close();
                    }
                }
            });
        }
        if let Some(now) = self.ed.harmonic() {
            let tip = "A diamond a fourth above shows where to touch the string. It sounds two octaves higher.";
            if ui.selectable_label(now, "Artificial harmonic").on_hover_text(tip).clicked() {
                self.ed.toggle_harmonic();
                ui.close();
            }
        }
        if let Some(now) = self.ed.fingered() {
            ui.separator();
            ui.weak("Heads");
            ui.horizontal_wrapped(|ui| {
                for (head, name) in [(Head::Diamond, "Diamond"), (Head::X, "Cross"), (Head::CircleX, "Cross in a circle"), (Head::Triangle, "Triangle"), (Head::Slash, "Slash")] {
                    if self.glyph(ui, engrave::head_glyph(head, Base::Quarter), 40.0, now.head == head, true, name).clicked() {
                        self.ed.set_head(head);
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        for (a, name) in [(Arpeggio::Up, "Spread the chord upwards"), (Arpeggio::Down, "Spread the chord downwards")] {
            if ui.button(name).clicked() {
                self.ed.arpeggio(a);
                ui.close();
            }
        }
        if ui.button("Glissando to the next note").clicked() {
            self.ed.glissando();
            ui.close();
        }
    }

    fn tremolo_menu(&mut self, ui: &mut Ui) {
        ui.set_max_width(TOUCH * 4.0 + 24.0);
        ui.horizontal(|ui| {
            for (n, name) in [(1, "One stroke"), (2, "Two strokes"), (3, "Three strokes"), (4, "Four strokes")] {
                let ch = char::from_u32(0xE21F + n as u32).unwrap_or(' ');
                if self.glyph(ui, ch, 36.0, false, true, name).clicked() {
                    self.ed.tremolo(n);
                    ui.close();
                }
            }
        });
        if ui.button("With the next note").clicked() {
            self.ed.tremolo_between();
            ui.close();
        }
        if ui.button("No tremolo").clicked() {
            self.ed.tremolo(0);
            ui.close();
        }
    }

    fn grace_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(190.0);
        if ui.button("Add before the note  (/)").clicked() {
            self.ed.add_grace(false);
            ui.close();
        }
        if ui.button("Add after the note").clicked() {
            self.ed.add_grace(true);
            ui.close();
        }
        let Some((_, _, g)) = self.ed.selected_graces() else { return };
        let (mut slash, mut slur) = (g.slash, g.slur);
        ui.separator();
        if ui.checkbox(&mut slash, "Stroke through the stem").clicked() {
            self.ed.change_graces(|g| g.slash = slash);
        }
        if ui.checkbox(&mut slur, "Slurred to the note").clicked() {
            self.ed.change_graces(|g| g.slur = slur);
        }
        if ui.button("Remove them").clicked() {
            self.ed.change_graces(|g| g.notes.clear());
            ui.close();
        }
    }

    fn set_time(&mut self, m: usize, t: TimeSig) {
        if !self.ed.edit(|x| x.set_time(m, t)) {
            self.ed.notice = Some("A tuplet would cross a barline in that time signature.".into());
        }
    }

    fn measure_menu(&mut self, ui: &mut Ui) {
        ui.set_min_width(230.0);
        let m = self.ed.current_measure();
        let info = self.ed.score().measures[m].clone();
        ui.label(RichText::new(format!("From {}", spoken(self.ed.score(), m))).small().color(theme::FAINT));
        ui.menu_button("Time signature", |ui| tall(ui, |ui| {
            let signs = [(4, "C  (4/4)"), (2, "C with a stroke  (2/2)")].map(|(n, name)| (TimeSig::new(n, n).symbol(), name.to_string()));
            let plain = [(4, 4), (3, 4), (2, 4), (2, 2), (5, 4), (6, 4), (3, 8), (5, 8), (6, 8), (7, 8), (9, 8), (12, 8)]
                .map(|(b, u)| (Some(TimeSig::new(b, u)), format!("{b}/{u}")));
            for (t, name) in signs.into_iter().chain(plain) {
                let Some(t) = t else { continue };
                if ui.selectable_label(info.time == t, name).clicked() {
                    self.set_time(m, t);
                    ui.close();
                }
            }
            if ui.button("Other, or in groups…").on_hover_text("Such as 7/8 as 3+2+2").clicked() {
                let t = info.time;
                self.dialog = Dialog::Time { measure: m, beats: t.beats, unit: t.unit, groups: t.groups.to_string(), shown: t.look == TimeLook::Sum };
                ui.close();
            }
        }));
        ui.menu_button("Key signature", |ui| tall(ui, |ui| {
            for f in -7..=7 {
                if ui.selectable_label(info.key == Key::new(f), Key::new(f).name()).clicked() {
                    self.ed.edit(|x| x.set_key(m, Key::new(f)));
                    ui.close();
                }
            }
        }));
        let (staff, from, at) = self.ed.clef_place();
        let clef = self.ed.score().clef_on(staff, from, at);
        let pitched = !self.ed.score().parts[staff.part].at(from).is_kit();
        ui.add_enabled_ui(pitched, |ui| ui.menu_button("Clef", |ui| {
            let place = match (at.is_zero(), self.ed.writing) {
                (true, _) => format!("From {}", spoken(self.ed.score(), from)),
                (false, true) => "From the next note".into(),
                (false, false) => "From the selected note".into(),
            };
            ui.label(RichText::new(place).small().color(theme::FAINT));
            for c in Clef::PITCHED {
                if ui.selectable_label(clef == c, c.name()).clicked() {
                    self.ed.edit(|x| x.set_clef_from(staff, from, at, c));
                    ui.close();
                }
            }
        }));
        if !self.ed.can_divide().is_empty() && ui.button("Divide onto another staff").on_hover_text("Divisi: some of the players get a staff of their own for the selected measures").clicked() {
            self.ed.divide();
            ui.close();
        }
        if !self.ed.can_unite().is_empty() && ui.button("Back onto one staff").on_hover_text("Unison again, or in chords or voices").clicked() {
            self.ed.unite();
            ui.close();
        }
        for (n, name, tip) in [
            (1, "Repeat the measure before", "A sign to play again what was in the measure before"),
            (2, "Repeat the two before", "A sign over the barline, to play again what was in the two before"),
            (4, "Repeat the four before", "A sign over the barline, to play again what was in the four before"),
        ] {
            if self.ed.can_repeat(n.into()) && ui.button(name).on_hover_text(tip).clicked() {
                self.ed.repeat_before(n);
                ui.close();
            }
        }
        if self.ed.has_repeats() && ui.button("Write out what is repeated").on_hover_text("Notes in place of the signs").clicked() {
            self.ed.write_out();
            ui.close();
        }
        if ui.button("Change instrument…").on_hover_text("As when a flute player takes up the piccolo").clicked() {
            self.dialog = Dialog::Takes(Takes::new(staff.part, from));
        }
        // Where the selection starts, if that is known to the note.
        let ((tm, tat), end) = self.ed.time_selected().unwrap_or(((m, Frac::ZERO), (m, info.len())));
        if ui.button("Tempo…").on_hover_text("From the selected note on").clicked() {
            self.edit_tempo(tm, tat);
        }
        if ui.button("Rit., accel., a tempo…").on_hover_text("Over the selected notes").clicked() {
            let len = self.ed.score().between((tm, tat), end);
            self.edit_pace(tm, tat, len);
        }
        let marked = info.rehearsal.is_some();
        if ui.button(if marked { "Remove rehearsal mark" } else { "Add rehearsal mark" }).clicked() {
            let mark = next_mark(self.ed.score(), m);
            self.ed.edit(|x| x.set_info(m, |i| i.rehearsal = if marked { None } else { Some(mark) }));
        }
        if marked && ui.button("Change rehearsal mark…").clicked() {
            self.edit_rehearsal(m);
            ui.close();
        }
        let last = self.ed.block().map_or(m, |b| b.1.end - 1);
        ui.menu_button("Repeats and endings", |ui| tall(ui, |ui| self.repeat_menu(ui, m..last + 1)));
        ui.menu_button("Segno, coda and Fine", |ui| tall(ui, |ui| self.jump_menu(ui, m, last)));
        ui.menu_button("Line and page breaks", |ui| self.turn_menu(ui, last));
        ui.menu_button("Cue", |ui| tall(ui, |ui| self.cue_menu(ui)));
        ui.menu_button("Barline", |ui| {
            for (b, name) in [(Barline::Single, "Single"), (Barline::Double, "Double"), (Barline::Final, "Final")] {
                if ui.selectable_label(self.ed.score().measures[last].barline == b, name).clicked() {
                    self.ed.edit(|x| x.set_info(last, |i| i.barline = b));
                    ui.close();
                }
            }
            ui.separator();
            let now = self.ed.score().measures[last].fermata;
            for (a, name) in [(Articulation::ShortFermata, "Short fermata over it"), (Articulation::Fermata, "Fermata over it"), (Articulation::LongFermata, "Long fermata over it")] {
                if ui.selectable_label(now == Some(a), name).clicked() {
                    self.ed.edit(|x| x.set_info(last, |i| i.fermata = Some(a).filter(|a| now != Some(*a))));
                    ui.close();
                }
            }
        });
        if ui.button("Length of this measure…").on_hover_text("For a pickup, or one divided by a repeat").clicked() {
            let unit = i64::from(info.time.unit).max(info.len().den());
            let beats = info.len().num() * unit / info.len().den();
            self.dialog = Dialog::Length { measure: m, beats: beats.clamp(1, 64) as u8, unit: unit as u8 };
        }
        ui.separator();
        if ui.button("Insert a measure before").clicked() {
            self.ed.edit(|x| x.insert_measures(m, 1));
        }
        if ui.button("Add 8 measures at the end").clicked() {
            self.ed.edit(|x| x.append_measures(8));
        }
        let span = self.ed.block().map_or(m..m + 1, |b| b.1);
        let n = span.len();
        if ui.button(if n == 1 { "Delete this measure".into() } else { format!("Delete {n} measures") }).clicked() {
            self.ed.selection = Selection::None;
            self.ed.edit(|x| x.remove_measures(span));
        }
    }

    fn repeat_menu(&mut self, ui: &mut Ui, span: std::ops::Range<usize>) {
        ui.set_min_width(230.0);
        let (first, last) = (self.ed.score().measures[span.start].clone(), self.ed.score().measures[span.end - 1].clone());
        let what = if span.len() == 1 { "Repeat this measure".into() } else { format!("Repeat {} measures", span.len()) };
        if ui.button(what).clicked() {
            self.ed.edit(|x| x.repeat(span.clone()));
            ui.close();
        }
        ui.separator();
        if ui.selectable_label(first.repeat_start, "Repeat starts here").clicked() {
            self.ed.edit(|x| x.set_info(span.start, |i| i.repeat_start = !i.repeat_start));
            ui.close();
        }
        if ui.selectable_label(last.repeat_end.is_some(), "Repeat ends here").clicked() {
            let end = if last.repeat_end.is_some() { None } else { Some(2) };
            self.ed.edit(|x| x.set_info(span.end - 1, |i| i.repeat_end = end));
            ui.close();
        }
        if let Some(times) = last.repeat_end {
            ui.menu_button(format!("Played {times} times"), |ui| {
                for n in 2..=8 {
                    if ui.selectable_label(times == n, format!("{n} times")).clicked() {
                        self.ed.edit(|x| x.set_info(span.end - 1, |i| i.repeat_end = Some(n)));
                        ui.close();
                    }
                }
            });
        }
        ui.separator();
        let choices: [(&[u8], &str); 5] = [
            (&[1], "First ending"),
            (&[2], "Second ending"),
            (&[3], "Third ending"),
            (&[1, 2], "First and second endings together"),
            (&[], "No ending"),
        ];
        for (times, name) in choices {
            if ui.selectable_label(first.ending == times, name).clicked() {
                self.ed.edit(|x| x.set_ending(span.clone(), times));
                ui.close();
            }
        }
    }

    fn jump_menu(&mut self, ui: &mut Ui, first: usize, last: usize) {
        ui.set_min_width(230.0);
        let (a, b) = (self.ed.score().measures[first].clone(), self.ed.score().measures[last].clone());
        let [start, end] = [first, last].map(|m| spoken(self.ed.score(), m));
        ui.label(RichText::new(format!("At the start of {start}")).small().color(theme::FAINT));
        type Toggle = fn(&mut MeasureInfo);
        let mut toggle = |ui: &mut Ui, on: bool, name: &str, m: usize, f: Toggle| {
            if ui.selectable_label(on, name).clicked() {
                self.ed.edit(|x| x.set_info(m, f));
                ui.close();
            }
        };
        toggle(ui, a.segno, "Segno", first, |i| i.segno = !i.segno);
        toggle(ui, a.coda, "Coda", first, |i| i.coda = !i.coda);
        ui.separator();
        ui.label(RichText::new(format!("At the end of {end}")).small().color(theme::FAINT));
        toggle(ui, b.to_coda, "To Coda", last, |i| i.to_coda = !i.to_coda);
        toggle(ui, b.fine, "Fine", last, |i| i.fine = !i.fine);
        for jump in Jump::ALL {
            if ui.selectable_label(b.jump == Some(jump), jump.name()).clicked() {
                let new = if b.jump == Some(jump) { None } else { Some(jump) };
                self.ed.edit(|x| x.set_info(last, |i| i.jump = new));
                ui.close();
            }
        }
    }

    /// A button for each sound of the percussion under the cursor.
    fn drums(&mut self, ui: &mut Ui) {
        let instrument = self.ed.instrument(self.ed.cursor).clone();
        ScrollArea::vertical().max_height(112.0).auto_shrink([false, true]).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for d in &instrument.kit {
                    let on = self.ed.last_written() == Some(d.at);
                    let r = ui.add(Button::new(&d.name).selected(on).min_size(vec2(TOUCH * 1.6, TOUCH)));
                    if self.take.is_some() {
                        // A stroke counts from when it lands.
                        if r.contains_pointer() && ui.input(|i| i.pointer.primary_pressed()) {
                            let now = take::now();
                            self.play_key(now, d.key, true);
                            if let Some(t) = &mut self.take {
                                t.key(now + 0.1, d.key, false);
                            }
                        }
                    } else if r.clicked() {
                        self.ed.writing = true;
                        self.ed.type_drum(d.at);
                        self.canvas.reveal = true;
                    }
                }
                if ui.add(Button::new("Sounds…").min_size(vec2(TOUCH, TOUCH))).on_hover_text("Choose what there is to play, and how it is written").clicked() {
                    let kit = Box::new(Kit::new(&instrument, self.ed.last_written()));
                    self.dialog = Dialog::Sounds { part: self.ed.cursor.staff.part, kit };
                }
            });
        });
    }

    fn piano(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let h = 112.0;
            if ui.add_sized([TOUCH, h], Button::new("‹")).on_hover_text("Lower").clicked() {
                self.octave = (self.octave - 1).max(0);
            }
            let width = ui.available_width() - TOUCH - ui.spacing().item_spacing.x;
            let whites = ((width / 40.0) as i32).clamp(7, 22);
            let (rect, r) = ui.allocate_exact_size(vec2(width, h), Sense::click_and_drag());
            r.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, "Piano keyboard"));
            let w = rect.width() / whites as f32;
            let midi = |white: i32| 12 * (self.octave + 1 + white.div_euclid(7)) + [0, 2, 4, 5, 7, 9, 11][white.rem_euclid(7) as usize];
            let black = |white: i32| ![2, 6].contains(&white.rem_euclid(7));
            let pressed = ui.input(|i| i.pointer.primary_pressed() && r.contains_pointer()).then(|| r.interact_pointer_pos().or(r.hover_pos())).flatten();
            let mut hit = None;
            if let Some(p) = pressed {
                let x = (p.x - rect.left()) / w;
                hit = Some(midi((x as i32).min(whites - 1)));
                let near = x.round() as i32 - 1;
                if p.y < rect.top() + h * 0.6 && near >= 0 && near + 1 < whites && black(near) && (x - x.round()).abs() < 0.32 {
                    hit = Some(midi(near) + 1);
                }
            }
            let held = |m: i32| ui.input(|i| i.pointer.primary_down()) && self.canvas_key(ui) == Some(m);
            for i in 0..whites {
                let key = egui::Rect::from_min_size(rect.min + vec2(i as f32 * w, 0.0), vec2(w - 1.5, h));
                let fill = if hit == Some(midi(i)) || held(midi(i)) { theme::ACCENT } else { theme::PAPER };
                ui.painter().rect_filled(key, egui::CornerRadius { nw: 0, ne: 0, sw: 5, se: 5 }, fill);
                if i % 7 == 0 {
                    let at = key.center_bottom() - vec2(0.0, 6.0);
                    let name = format!("C{}", self.octave + i / 7);
                    ui.painter().text(at, egui::Align2::CENTER_BOTTOM, name, egui::FontId::proportional(12.0), Color32::from_gray(110));
                }
            }
            for i in (0..whites - 1).filter(|i| black(*i)) {
                let key = egui::Rect::from_min_size(rect.min + vec2((i + 1) as f32 * w - w * 0.3, 0.0), vec2(w * 0.6, h * 0.6));
                let fill = if hit == Some(midi(i) + 1) || held(midi(i) + 1) { theme::ACCENT } else { theme::INK };
                ui.painter().rect_filled(key, egui::CornerRadius { nw: 0, ne: 0, sw: 4, se: 4 }, fill);
            }
            ui.data_mut(|d| {
                if let Some(m) = hit {
                    d.insert_temp(egui::Id::unique("held key"), m);
                }
            });
            if self.take.is_some() {
                let up = ui.input(|i| !i.pointer.primary_down());
                if let Some(k) = self.pressed.take_if(|_| hit.is_some() || up) {
                    self.play_key(take::now(), k, false);
                }
                if let Some(k) = hit.and_then(|m| u8::try_from(m).ok()).filter(|k| *k < 128) {
                    self.play_key(take::now(), k, true);
                    self.pressed = Some(k);
                }
            } else if let Some(m) = hit {
                self.ed.writing = true;
                self.ed.type_key(m);
                self.canvas.reveal = true;
            }
            if ui.add_sized([TOUCH, h], Button::new("›")).on_hover_text("Higher").clicked() {
                self.octave = (self.octave + 1).min(7);
            }
        });
    }

    fn canvas_key(&self, ui: &Ui) -> Option<i32> {
        ui.data(|d| d.get_temp(egui::Id::unique("held key")))
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let mut open = true;
        // Whether to go and see what became of the pages.
        let mut shown = false;
        let mut dialog = std::mem::take(&mut self.dialog);
        let title = match &dialog {
            Dialog::None => return,
            Dialog::New(NewScore { players: Some(p), .. }) | Dialog::Instruments(p) => p.title(),
            Dialog::New(_) => "New score",
            Dialog::Shelf { .. } => "My scores",
            Dialog::Takes(_) => "Change instrument",
            Dialog::Versions(_) => "Earlier versions",
            Dialog::Sharing => "Staves in the condensed score",
            Dialog::Sounds { kit, .. } => kit.title(),
            Dialog::Mixer => "Mixer",
            Dialog::Header(_) => "Title and composer",
            Dialog::GoTo(_) => "Go to",
            Dialog::Transpose { .. } => "Transpose the score",
            Dialog::Length { .. } => "Length of the measure",
            Dialog::Time { .. } => "Time signature",
            Dialog::Tempo { .. } => "Tempo",
            Dialog::Pace { .. } => "Change of tempo",
            Dialog::Pages { .. } => "Page setup",
            Dialog::Rehearsal { .. } => "Rehearsal mark",
            Dialog::Words { .. } => "Text",
            Dialog::Chord { .. } => "Chord symbol",
            Dialog::Audio(_) => "Export the sound",
            Dialog::Lost(_) => "Some markings were left out",
        };
        let modal = egui::Modal::new(egui::Id::unique("dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.0).min(440.0));
            ui.label(RichText::new(title).font(theme::title_font(24.0)));
            ui.add_space(8.0);
            match &mut dialog {
                Dialog::None => {}
                Dialog::New(NewScore { players: editing @ Some(_), ensemble, .. }) => {
                    let Some(players) = editing else { return };
                    let out = players.show(ui, &ensemble.instruments, &mut self.canvas.painter);
                    if let Some((i, at)) = out.heard {
                        self.playback.listen(i, at, ctx);
                    }
                    if let Some(c) = out.change {
                        c.make(&mut ensemble.instruments);
                    }
                    if let Some(name) = out.save {
                        ensemble.name = name.clone();
                        self.keep_ensemble(name, ensemble.instruments.clone());
                    }
                    if out.done {
                        *editing = None;
                    }
                }
                Dialog::New(n) => {
                    if let Some(s) = new_score(ui, n, &mut self.ensembles, &mut open) {
                        self.load(s);
                    }
                }
                Dialog::Lost(lost) => {
                    ui.label("Fullscore can't show these yet. The file you opened is unchanged.");
                    ui.add_space(4.0);
                    ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        lost.iter().for_each(|l| drop(ui.label(format!("•  {l}"))));
                    });
                    ui.add_space(8.0);
                    if ui.button("OK").clicked() {
                        open = false;
                    }
                }
                Dialog::Audio(r) => match r.show(ui, self.ed.score(), || self.playback.bank(ctx)) {
                    Some(Outcome::Save(file, format)) => {
                        let mut title = self.ed.score().header.title.clone();
                        if let Some(part) = r.part() {
                            let name = &self.ed.score().parts[part].instrument.name;
                            title = if title.is_empty() { name.clone() } else { format!("{title} - {name}") };
                        }
                        files::save(self.tx.clone(), ctx.clone(), files::file_name(&title, format.extension()), file);
                        open = false;
                    }
                    Some(Outcome::Cancel) => open = false,
                    None => {}
                },
                Dialog::Shelf { all, deleting } => open = self.my_scores(ui, all.as_mut(), deleting),
                Dialog::Versions(all) => open = self.versions(ui, all.as_deref()),
                Dialog::Takes(t) => {
                    if let Some(chosen) = t.show(ui, self.ed.score()) {
                        open = false;
                        if let Some(i) = chosen {
                            self.ed.edit(|x| x.set_instrument(t.part, t.measure, i));
                        }
                    }
                }
                Dialog::Sounds { part, kit } => {
                    let out = kit.show(ui, &mut self.canvas.painter);
                    if let Some((i, at)) = out.heard {
                        self.playback.listen(i, at, ctx);
                    }
                    if let Some(c) = out.change {
                        self.ed.edit(|t| t.set_kit(*part, &c.old, c.new, &c.moved));
                        self.ed.selection = Selection::None;
                    }
                    open = !out.done;
                }
                Dialog::Mixer => open = self.mixer(ui),
                Dialog::Instruments(players) => {
                    let now: Vec<Instrument> = self.ed.score().parts.iter().map(|p| p.instrument.clone()).collect();
                    let out = players.show(ui, &now, &mut self.canvas.painter);
                    if let Some((i, at)) = out.heard {
                        self.playback.listen(i, at, ctx);
                    }
                    if let Some(c) = out.change {
                        self.change_players(c);
                    }
                    if let Some(name) = out.save {
                        self.keep_ensemble(name, now);
                    }
                    open = !out.done;
                }
                Dialog::Sharing => {
                    let (change, done) = crate::players::sharing(ui, self.ed.score());
                    if let Some((part, with)) = change {
                        self.ed.edit(|t| t.set_sharing(part, with));
                    }
                    open = !done;
                }
                Dialog::Header(h) => {
                    field(ui, "Title", &mut h.title);
                    field(ui, "Subtitle", &mut h.subtitle);
                    field(ui, "Composer", &mut h.composer);
                    if let Some(ok) = confirm(ui, "Apply") {
                        if ok {
                            let h = h.clone();
                            self.ed.edit(|t| t.set_header(h));
                        }
                        open = false;
                    }
                }
                Dialog::Rehearsal { measure, text } => {
                    let r = field(ui, "Such as A, 12 or Trio", text);
                    let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.memory(|m| m.focused().is_none()) && !entered {
                        r.request_focus();
                    }
                    if let Some(ok) = confirm(ui, "Apply").or(entered.then_some(true)) {
                        if ok {
                            let text = Some(text.trim().to_string()).filter(|t| !t.is_empty());
                            self.ed.edit(|x| x.set_info(*measure, |i| i.rehearsal = text));
                        }
                        open = false;
                    }
                }
                Dialog::Words { expression, text } => {
                    let r = field(ui, "Text", text);
                    let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    // Ready to type into, unless something else has been chosen since.
                    if ui.memory(|m| m.focused().is_none()) && !entered {
                        r.request_focus();
                    }
                    let line = self.ed.line_words().is_some();
                    if !line {
                        ui.radio_value(expression, false, "Playing instruction, above the staff");
                        ui.radio_value(expression, true, "Expression, in italics below the staff");
                    }
                    if let Some(ok) = confirm(ui, "Apply").or(entered.then_some(true)) {
                        let text = text.trim().to_string();
                        if ok && line && !text.is_empty() {
                            self.ed.set_line_words(text);
                        } else if ok && !text.is_empty() {
                            self.ed.words(if *expression { DirectionKind::Expression(text) } else { DirectionKind::Technique(text) });
                        }
                        open = false;
                    }
                }
                Dialog::Chord { at, text } => {
                    let r = field(ui, "Such as Am7, F#7b9 or C/E", text);
                    let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.memory(|m| m.focused().is_none()) && !entered {
                        r.request_focus();
                    }
                    let read = text.parse::<Harmony>();
                    let fine = read.is_ok() || text.trim().is_empty();
                    // Always as tall, so that nothing moves while typing.
                    ui.horizontal(|ui| {
                        ui.set_min_height(40.0);
                        ui.label(RichText::new(read.map_or(String::new(), |h| h.text())).font(theme::title_font(28.0)));
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        let next = ui.add_enabled(fine, Button::new(RichText::new("Next note").strong()).fill(theme::ACCENT));
                        let next = next.on_hover_text("Enter").clicked() || entered && fine;
                        let done = ui.add_enabled(fine, Button::new("Done")).clicked();
                        if next || done {
                            self.ed.set_chord(*at, text);
                        }
                        if ui.button("Cancel").clicked() || done {
                            open = false;
                        }
                        if next {
                            match self.ed.chord_after(*at) {
                                Some(to) => (*at, *text) = (to, self.ed.chord_at(to)),
                                None => open = false,
                            }
                            self.canvas.reveal = true;
                        }
                    });
                }
                Dialog::GoTo(text) => {
                    let r = field(ui, "Measure number or rehearsal mark", text);
                    let entered = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if ui.memory(|m| m.focused().is_none()) && !entered {
                        r.request_focus();
                    }
                    let s = self.ed.score();
                    let typed = s.find_measure(text);
                    let mut to = None;
                    ScrollArea::vertical().max_height(ctx.content_rect().height() * 0.45).show(ui, |ui| {
                        for (m, name) in landmarks(s) {
                            if ui.selectable_label(false, format!("{name}  ({})", spoken(s, m))).clicked() {
                                to = Some(m);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let go = ui.add_enabled(typed.is_some(), Button::new(RichText::new("Go").strong()).fill(theme::ACCENT)).clicked();
                        if go || entered {
                            to = typed;
                        }
                        open = !ui.button("Cancel").clicked();
                    });
                    if let Some(m) = to {
                        self.ed.go_to(m);
                        self.canvas.go = true;
                        open = false;
                    }
                }
                Dialog::Transpose { by, up } => {
                    ui.horizontal(|ui| {
                        for (way, name) in [(true, "Up"), (false, "Down")] {
                            ui.selectable_value(up, way, name);
                        }
                        egui::ComboBox::from_id_salt("interval").width(190.0).selected_text(Interval::NAMED[*by].1).show_ui(ui, |ui| {
                            for (i, (_, name)) in Interval::NAMED.iter().enumerate() {
                                ui.selectable_value(by, i, *name);
                            }
                        });
                    });
                    let interval = if *up { Interval::NAMED[*by].0 } else { Interval::NAMED[*by].0.inverse() };
                    let key = self.ed.score().measures[0].key;
                    let says = format!("From {} to {}, with every change of key and chord symbol", key.name(), key.transpose(interval).0.name());
                    ui.add_space(4.0);
                    ui.label(RichText::new(says).small().color(theme::FAINT));
                    let done = confirm(ui, "Transpose");
                    if done == Some(true) {
                        self.ed.selection = Selection::None;
                        self.ed.edit(|t| t.transpose_score(interval));
                    }
                    open = done.is_none();
                }
                Dialog::Length { measure, beats, unit } => {
                    ui.horizontal(|ui| time_fields(ui, beats, unit));
                    let full = self.ed.score().measures[*measure].time;
                    let mut len = Frac::new((*beats).into(), (*unit).into());
                    let mut done = confirm(ui, "Apply");
                    if ui.button(format!("{full}, as the time signature says")).clicked() {
                        (len, done) = (full.len(), Some(true));
                    }
                    if done == Some(true) && !self.ed.edit(|x| x.set_length(*measure, len)) {
                        self.ed.notice = Some("There are notes or marks in the part that would go. Move or delete them first.".into());
                    }
                    open = done.is_none();
                }
                Dialog::Time { measure, beats, unit, groups, shown } => {
                    ui.horizontal(|ui| time_fields(ui, beats, unit));
                    field(ui, "Groups of beats, such as 3+2 (or leave empty)", groups);
                    ui.checkbox(shown, "Write the groups out");
                    let plain = TimeSig::new(*beats, *unit);
                    let parsed = groups.parse::<Groups>().ok();
                    let time = parsed.and_then(|g| plain.grouped(g, *shown && !g.is_empty()));
                    if time.is_none() {
                        ui.label(RichText::new(format!("The groups should add up to {beats}.")).color(theme::FAINT));
                    }
                    if let Some(ok) = confirm(ui, "Apply") {
                        match time {
                            Some(t) if ok => {
                                self.set_time(*measure, t);
                                open = false;
                            }
                            _ => open = ok,
                        }
                    }
                }
                Dialog::Tempo { measure, at, text, quarters } => {
                    field(ui, "Marking, such as Allegro", text);
                    ui.horizontal(|ui| {
                        ui.label("♩ =");
                        ui.add(egui::DragValue::new(quarters).range(20.0..=300.0).max_decimals(0));
                    });
                    if let Some(ok) = confirm(ui, "Apply") {
                        if ok {
                            let t = Tempo { text: text.trim().into(), quarters: *quarters };
                            self.ed.edit(|x| x.set_info(*measure, |i| i.set_pace(*at, Pace::Mark(t))));
                        }
                        open = false;
                    }
                    let set = self.ed.score().measures[*measure].paces().iter().any(|t| t.at == *at && matches!(t.kind, Pace::Mark(_)));
                    if set && ui.button("Remove tempo").clicked() {
                        self.ed.edit(|x| x.set_info(*measure, |i| i.clear_pace(*at, 0)));
                        open = false;
                    }
                }
                Dialog::Pages { part, pages, all } => {
                    let who = part.map_or("The full score".into(), |p| format!("Part for {}", self.ed.score().parts[p].instrument.name));
                    ui.label(RichText::new(who).color(theme::FAINT));
                    ui.add_space(4.0);
                    ScrollArea::vertical().max_height(ctx.content_rect().height() - 190.0).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.selectable_value(&mut pages.paper, None, "Automatic").on_hover_text("A4, or A3 for more than 14 staves");
                            for p in PaperSize::ALL {
                                ui.selectable_value(&mut pages.paper, Some(p), p.name());
                            }
                        });
                        ui.checkbox(&mut pages.landscape, "Landscape");
                        ui.horizontal(|ui| {
                            let usual = if part.is_some() { 7.0 } else { 5.0 };
                            let mut set = pages.staff.is_some();
                            if ui.checkbox(&mut set, "Staff height").on_hover_text("Otherwise as large as is usual and fits").changed() {
                                pages.staff = set.then_some(usual);
                            }
                            let mut mm = pages.staff.unwrap_or(usual);
                            let drag = egui::DragValue::new(&mut mm).range(Pages::SMALLEST..=Pages::LARGEST).speed(0.05).fixed_decimals(1).suffix(" mm");
                            if ui.add_enabled(set, drag).changed() {
                                pages.staff = Some(mm);
                            }
                        });
                        if part.is_some() {
                            ui.checkbox(all, "The same for every part");
                        }
                    });
                    if let Some(ok) = confirm(ui, "Apply") {
                        if ok {
                            let parts = if *all { 0..self.ed.score().parts.len() } else { 0..0 };
                            self.ed.edit(|t| {
                                t.set_pages(*part, *pages);
                                parts.for_each(|p| t.set_pages(Some(p), *pages));
                            });
                            shown = true;
                        }
                        open = false;
                    }
                }
                Dialog::Pace { measure, at, len, text, way, to, old } => {
                    let most = ctx.content_rect().height() - if *old { 190.0 } else { 150.0 };
                    ScrollArea::vertical().max_height(most).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            for words in ["rit.", "rall.", "allarg.", "accel.", "string.", "a tempo"] {
                                if ui.selectable_label(text == words, words).clicked() {
                                    *text = words.into();
                                    *way = pace_words(words).unwrap_or(*way);
                                }
                            }
                        });
                        if field(ui, "Words", text).changed() {
                            *way = pace_words(text).unwrap_or(*way);
                        }
                        ui.radio_value(way, PaceWords::Slower, if *old { "Slows down" } else { "Slows down over the selection" });
                        ui.radio_value(way, PaceWords::Faster, if *old { "Speeds up" } else { "Speeds up over the selection" });
                        ui.radio_value(way, PaceWords::Back, "Goes back to the last tempo marked");
                        let usual = if *way == PaceWords::Faster { FASTER } else { SLOWER };
                        // Always as tall, so that the buttons stay in place.
                        ui.add_enabled_ui(*way != PaceWords::Back, |ui| ui.horizontal(|ui| {
                            let mut set = to.is_some();
                            if ui.checkbox(&mut set, "End at").on_hover_text("Otherwise a tempo mark at the end is reached, or a moderate change is made").changed() {
                                *to = set.then_some(usual);
                            }
                            let mut percent = to.unwrap_or(usual) * 100.0;
                            let drag = egui::DragValue::new(&mut percent).range(20.0..=400.0).max_decimals(0).suffix("% of the speed");
                            if ui.add_enabled(set, drag).changed() {
                                *to = Some(percent / 100.0);
                            }
                        }));
                    });
                    if let Some(ok) = confirm(ui, "Apply") {
                        let words = text.trim().to_string();
                        if ok && !words.is_empty() {
                            let kind = match way {
                                PaceWords::Back => Pace::Back(words),
                                way => Pace::Gradual(Gradual { text: words, faster: *way == PaceWords::Faster, len: *len, to: *to }),
                            };
                            // What was there is replaced, whichever it was. A tempo mark stays.
                            self.ed.edit(|x| x.set_info(*measure, |i| {
                                i.tempos.retain(|t| t.at != *at || matches!(t.kind, Pace::Mark(_)));
                                i.set_pace(*at, kind);
                            }));
                        }
                        open = false;
                    }
                    if *old && ui.button("Remove").clicked() {
                        self.ed.edit(|x| x.set_info(*measure, |i| i.tempos.retain(|t| t.at != *at || matches!(t.kind, Pace::Mark(_)))));
                        open = false;
                    }
                }
            }
        });
        if shown && !self.ed.is_condensed() {
            self.set_paper(Paper::Pages);
        }
        // A dialog is centred by the size it had before. Without another look it would stay off centre
        // and jump away from the next tap.
        let (id, size) = (egui::Id::unique("dialog size"), modal.response.rect.size());
        if ctx.data(|d| d.get_temp(id)) != Some(size) {
            ctx.data_mut(|d| d.insert_temp(id, size));
            ctx.request_repaint();
        }
        if open && !modal.should_close() {
            self.dialog = dialog;
        }
    }

    /// How loud each part is played. Says whether to go on showing it.
    fn mixer(&mut self, ui: &mut Ui) -> bool {
        let height = ui.ctx().content_rect().height() * 0.55;
        let score = self.ed.score();
        // Names cut off would leave two clarinets looking the same.
        let brief = ui.available_width() < 400.0;
        let name = |i: &Instrument| if brief && !i.short.is_empty() { i.short.clone() } else { i.name.clone() };
        let row = |(i, p): (usize, &Part)| (name(&p.instrument), p.mix, score.gain(i) == 0.0);
        let rows: Vec<(String, Mix, bool)> = score.parts.iter().enumerate().map(row).collect();
        ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for (part, (name, old, silent)) in rows.iter().enumerate() {
                let mut mix = *old;
                ui.allocate_ui_with_layout(vec2(ui.available_width(), TOUCH), Flow::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    // Clear of the scroll bar.
                    ui.add_space(6.0);
                    if tool(ui, "Solo", mix.solo, true).on_hover_text("Hear only this, and others set to solo").named(&format!("{name}: solo")).clicked() {
                        mix.solo = !mix.solo;
                    }
                    if tool(ui, "Mute", mix.mute, true).named(&format!("{name}: mute")).clicked() {
                        mix.mute = !mix.mute;
                    }
                    ui.add_space(4.0);
                    if tool(ui, "+", false, mix.loudness < Mix::LOUDEST).named(&format!("{name}: louder")).clicked() {
                        mix.loudness += LOUDER;
                    }
                    let says = if mix.loudness > 0 { format!("+{}", mix.loudness) } else { mix.loudness.to_string().replace('-', "−") };
                    ui.add_sized([30.0, TOUCH], egui::Label::new(says)).on_hover_text("Decibels louder or softer than usual");
                    if tool(ui, "–", false, mix.loudness > Mix::SOFTEST).named(&format!("{name}: softer")).clicked() {
                        mix.loudness -= LOUDER;
                    }
                    let color = if *silent { theme::FAINT } else { theme::TEXT };
                    ui.with_layout(Flow::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(RichText::new(name).color(color)).truncate()));
                });
                mix.loudness = mix.loudness.clamp(Mix::SOFTEST, Mix::LOUDEST);
                self.ed.doc.set_mix(part, mix);
            }
        });
        ui.add_space(8.0);
        let mut stay = true;
        ui.horizontal(|ui| {
            self.play_button(ui);
            if ui.add_enabled(rows.iter().any(|r| !r.1.is_plain()), Button::new("Everyone as usual")).clicked() {
                (0..rows.len()).for_each(|p| self.ed.doc.set_mix(p, Mix::default()));
            }
            stay = !ui.button("Close").clicked();
        });
        stay
    }

    /// The list of all scores. Says whether to go on showing it.
    fn my_scores(&mut self, ui: &mut Ui, all: Option<&mut Vec<shelf::Entry>>, deleting: &mut Option<usize>) -> bool {
        let mut stay = true;
        let height = ui.ctx().content_rect().height() * 0.6;
        let now = Shelf::now();
        let open = self.place.as_ref().map(|p| p.0.clone());
        let Some(all) = all else {
            ui.label("Looking…");
            return !ui.button("Close").clicked();
        };
        if all.is_empty() {
            ui.label("Scores you start or open are kept here.");
        }
        let mut gone = None;
        ScrollArea::vertical().max_height(height).auto_shrink([false, true]).show(ui, |ui| {
            for (i, e) in all.iter().enumerate() {
                let title = if e.title.trim().is_empty() { "Untitled" } else { &e.title };
                let is_open = open.as_ref() == Some(&e.id);
                ui.allocate_ui_with_layout(vec2(ui.available_width(), ROW), Flow::right_to_left(Align::Center), |ui| {
                    ui.add_space(6.0);
                    if *deleting == Some(i) {
                        if ui.button("Keep").clicked() {
                            *deleting = None;
                        }
                        if ui.add(Button::new(RichText::new("Delete").strong().color(Color32::WHITE)).fill(theme::DANGER)).clicked() {
                            gone = Some(i);
                        }
                        ui.with_layout(Flow::left_to_right(Align::Center), |ui| ui.add(egui::Label::new(format!("Delete {title} for good?")).truncate()));
                        return;
                    }
                    if ui.button("Delete…").clicked() {
                        *deleting = Some(i);
                    }
                    let mut about = if is_open { "Open now".to_string() } else { shelf::ago(e.changed, now) };
                    about += &if e.parts == 1 { ", 1 part".into() } else { format!(", {} parts", e.parts) };
                    if !e.composer.is_empty() {
                        about = format!("{}, {about}", e.composer);
                    }
                    if entry_button(ui, title, &about, is_open).clicked() {
                        stay = false;
                        if !is_open {
                            self.shelf.get(&e.id);
                        }
                    }
                });
            }
        });
        if let Some(i) = gone {
            *deleting = None;
            let e = all.remove(i);
            self.shelf.remove(&e.id);
            if open == Some(e.id) {
                self.leave();
            }
        }
        ui.add_space(8.0);
        stay && !ui.button("Close").clicked()
    }

    /// Makes a change to the instruments of the score.
    fn change_players(&mut self, change: Change) {
        let full = self.ed.view.parts.len() == self.ed.score().parts.len();
        self.ed.edit(|t| change.edit(t));
        self.ed.selection = Selection::None;
        if full {
            self.ed.show_part(None);
        }
        self.fitted = false;
    }

    fn keep_ensemble(&mut self, name: String, instruments: Vec<Instrument>) {
        self.ed.notice = Some(format!("Saved {name} as an ensemble."));
        self.ensembles.retain(|e| e.name != name);
        self.ensembles.push(Ensemble { name, instruments });
        self.ensembles.sort_by_key(|e| e.name.to_lowercase());
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if let Some(n) = self.ed.notice.take() {
            // Long enough to read twice.
            let time = 4.0 + n.chars().count() as f64 * 0.06;
            self.notice = Some((n, now + time));
        }
        let Some((text, until)) = &self.notice else { return };
        if now > *until {
            self.notice = None;
            return;
        }
        egui::Area::new(egui::Id::unique("notice")).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 68.0)).interactable(false).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).fill(theme::BAR).inner_margin(12.0).show(ui, |ui| ui.label(text));
        });
        ctx.request_repaint_after_secs(0.5);
    }
}

impl eframe::App for App {
    #[cfg(target_os = "ios")]
    fn raw_input_hook(&mut self, ctx: &egui::Context, input: &mut egui::RawInput) {
        crate::ios::keep_clear(ctx, input);
    }

    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        self.keys(&ctx);
        #[cfg(target_os = "ios")]
        crate::ios::settle(&ctx);
        if std::mem::take(&mut self.fresh) && ctx.content_rect().width() < PHONE && self.ed.view.parts.len() > 1 {
            // A full score is unreadable on a phone: open on the first violins, or the first part.
            let first = self.ed.score().parts.iter().position(|p| p.instrument.id == "violin").unwrap_or(0);
            self.ed.show_part(Some(first));
        }

        // Bars reach under a status bar, a notch or rounded corners, but what is in them doesn't.
        let (all, safe) = (ctx.viewport_rect(), ctx.content_rect());
        let edge = [safe.left() - all.left(), all.right() - safe.right(), safe.top() - all.top(), all.bottom() - safe.bottom()].map(|x| x.ceil() as i8);
        let bar = |top, bottom| {
            let m = egui::Margin { left: 8 + edge[0], right: 8 + edge[1], top: 6 + top, bottom: 6 + bottom };
            egui::Frame::new().fill(theme::BAR).inner_margin(m)
        };
        Panel::top("top").frame(bar(edge[2], 0)).exact_size(56.0 + f32::from(edge[2])).show_separator_line(false).show(ui, |ui| self.top_bar(ui));
        if self.ed.singing.is_some() {
            Panel::top("lyrics").frame(bar(0, 0)).show_separator_line(false).show(ui, |ui| self.lyrics_bar(ui));
        }
        Panel::bottom("bottom").frame(bar(0, edge[3])).show_separator_line(false).show(ui, |ui| {
            if self.ed.is_condensed() {
                ui.horizontal_wrapped(|ui| {
                    ui.label("Put together from the parts, to read and to print. Double-tap a measure to change it.");
                    if ui.button("Back to the full score").clicked() {
                        self.show_part(None);
                    }
                });
                return;
            }
            if self.piano && self.ed.on_kit() {
                self.drums(ui);
            } else if self.piano {
                self.piano(ui);
            }
            let row = |id: &str| ScrollArea::horizontal().id_salt(id).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            row("notes").show(ui, |ui| self.note_bar(ui));
            row("marks").show(ui, |ui| self.mark_bar(ui));
        });
        let idle = matches!(self.dialog, Dialog::None);
        if idle && !ctx.egui_wants_keyboard_input() && !self.canvas.busy() {
            if self.take.is_some() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.take = None;
                self.pressed = None;
                self.playback.stop();
            }
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, egui::Key::Space)) {
                self.record();
            }
            if !self.ed.is_condensed() {
                shortcuts(ui, &mut self.ed, &mut self.canvas);
            }
            // With a button in focus, the space bar presses that instead.
            if ctx.memory(|m| m.focused()).is_none() && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
                self.play_or_pause();
            }
            let command = |k| ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, k));
            if command(egui::Key::S) {
                self.save_score(&ctx);
            }
            if command(egui::Key::O) {
                files::open(self.tx.clone(), ctx.clone());
            }
            let condensed = self.ed.is_condensed();
            if !condensed && command(egui::Key::K) {
                self.chord_symbols();
            }
            if command(egui::Key::G) {
                self.dialog = Dialog::GoTo(String::new());
            }
            if !condensed && command(egui::Key::L) {
                self.ed.sing();
            }
        }
        if let Some(trouble) = self.playback.frame(&self.ed, &ctx) {
            self.ed.notice = Some(trouble);
        }
        self.recording();
        let sides = egui::Margin { left: edge[0], right: edge[1], ..Default::default() };
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::PAPER).inner_margin(sides)).show(ui, |ui| {
            if !self.fitted {
                self.fitted = true;
                let whole = std::mem::take(&mut self.fit_whole);
                self.canvas.fit(&mut self.ed, ui.available_rect_before_wrap(), whole);
                if self.ed.writing {
                    self.canvas.reveal = true;
                }
            }
            self.canvas.show(ui, &mut self.ed, self.playback.playhead());
        });
        if std::mem::take(&mut self.canvas.opens) {
            self.open_mark();
        }
        self.ed.sing_where_selected();
        self.dialogs(&ctx);
        self.toast(&ctx);
        if let Some((loc, pitches)) = self.ed.sounded.take() {
            self.playback.hear(&self.ed, loc, &pitches, &ctx);
        }
        // Saving is done after a frame, and nobody may touch anything after the last change.
        let open = self.place.as_ref().map(|p| &p.0);
        if self.stored != self.ed.doc.saved() || self.next.as_ref() != open {
            ctx.request_repaint_after(SAVES + std::time::Duration::from_millis(100));
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.shelf.works() {
            self.keep();
            if let Some((id, _)) = &self.place {
                storage.set_string(shelf::OPEN, id.clone());
                self.next = Some(id.clone());
                if !self.moving && self.trouble.is_none() && storage.get_string(SAVED).is_some_and(|t| from_json(&t).is_ok()) {
                    storage.remove_string(SAVED);
                }
            }
        } else if self.stored != self.ed.doc.saved() {
            self.stored = self.ed.doc.saved();
            storage.set_string(SAVED, to_json(self.ed.score()));
        }
        storage.set_string(KEYBOARDS, if self.keyboards.used() { "yes" } else { "no" }.into());
        storage.set_string(ENSEMBLES, ensembles_to_json(&self.ensembles));
        for (key, on) in [(METRONOME, self.playback.metronome()), (COUNTS_IN, self.playback.counts_in), (LOOPS, self.playback.loops)] {
            storage.set_string(key, if on { "yes" } else { "no" }.into());
        }
        storage.set_string(SHORTEST, self.shortest.len().den().to_string());
        storage.set_string(RANGES, if self.canvas.ranges { "yes" } else { "no" }.into());
        storage.set_string(HEARS, if self.playback.hears { "yes" } else { "no" }.into());
    }

    fn auto_save_interval(&self) -> std::time::Duration {
        SAVES
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// A menu that scrolls where it is taller than the screen, as on a phone on its side.
fn tall(ui: &mut Ui, contents: impl FnOnce(&mut Ui)) {
    let room = ui.ctx().content_rect().height() - 40.0;
    ui.set_max_height(room);
    egui::ScrollArea::vertical().max_height(room).show(ui, contents);
}

/// What a tap in the mixer changes the loudness by, in decibels: clearly heard, but not much.
const LOUDER: i8 = 3;

/// Height of a score in the list.
const ROW: f32 = 52.0;

/// A button as wide as there is room, with a second line in small print.
fn entry_button(ui: &mut Ui, title: &str, about: &str, on: bool) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click());
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, title));
    let look = ui.style().interact_selectable(&r, on);
    ui.painter().rect(rect, look.corner_radius, look.weak_bg_fill, look.bg_stroke, egui::StrokeKind::Inside);
    let small = if on { look.text_color() } else { theme::FAINT };
    for (text, size, y, colour) in [(title, 16.0, 7.0, look.text_color()), (about, 12.0, 29.0, small)] {
        let mut job = egui::text::LayoutJob::simple_singleline(text.into(), egui::FontId::proportional(size), colour);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 24.0);
        let line = ui.painter().layout_job(job);
        ui.painter().galley(rect.min + vec2(12.0, y), line, colour);
    }
    r
}

pub trait Named {
    /// Says what a button that shows only a sign is for: to screen readers, and under the mouse.
    fn named(self, name: &str) -> Self;
}

impl Named for Response {
    fn named(self, name: &str) -> Response {
        self.ctx.accesskit_node_builder(self.id, |n| n.set_label(name));
        self.on_hover_text(name)
    }
}

/// A button with signs side by side.
pub fn icon_button(ui: &mut Ui, painter: &mut Painter, chs: &[char], em: f32, on: bool, enabled: bool, name: &str) -> Response {
    let (rect, r) = ui.allocate_exact_size(vec2(TOUCH, TOUCH), if enabled { Sense::click() } else { Sense::hover() });
    r.widget_info(|| WidgetInfo::selected(Role::Button, enabled, on, name));
    if ui.is_rect_visible(rect) {
        let style = ui.style().interact_selectable(&r, on);
        let fill = if on { theme::ACCENT } else if r.hovered() { style.weak_bg_fill } else { Color32::TRANSPARENT };
        ui.painter().rect(rect, 8.0, fill, if r.has_focus() { (2.0, Color32::WHITE) } else { (0.0, fill) }, egui::StrokeKind::Inside);
        let color = if enabled { theme::TEXT } else { theme::FAINT.gamma_multiply(0.5) };
        let mut mesh = Mesh::default();
        let pixel = 1.0 / ui.ctx().pixels_per_point();
        for (i, ch) in chs.iter().enumerate() {
            let beside = (i as f32 - (chs.len() as f32 - 1.0) / 2.0) * 14.0;
            icon(painter, *ch, rect.center() + vec2(beside, 0.0), em, pixel, color, &mut mesh);
        }
        ui.painter().add(Shape::mesh(mesh));
    }
    r.on_hover_text(name)
}

pub fn tool(ui: &mut Ui, text: &str, on: bool, enabled: bool) -> Response {
    ui.add_enabled(enabled, Button::new(text).selected(on).min_size(vec2(TOUCH, TOUCH)))
}

pub fn field(ui: &mut Ui, label: &str, value: &mut String) -> egui::Response {
    let l = ui.label(RichText::new(label).small().color(theme::FAINT));
    let r = ui.add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY).margin(vec2(10.0, 9.0)));
    ui.add_space(4.0);
    r.labelled_by(l.id)
}

/// `Some(true)` when accepted, `Some(false)` when cancelled.
pub fn confirm(ui: &mut Ui, accept: &str) -> Option<bool> {
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let ok = ui.add(Button::new(RichText::new(accept).strong()).fill(theme::ACCENT)).clicked();
        let cancel = ui.button("Cancel").clicked();
        if ok { Some(true) } else if cancel { Some(false) } else { None }
    })
    .inner
}

/// How many beats of which value.
fn time_fields(ui: &mut Ui, beats: &mut u8, unit: &mut u8) {
    ui.add(egui::DragValue::new(beats).range(1..=64));
    ui.label("/");
    egui::ComboBox::from_id_salt("unit").width(60.0).selected_text(unit.to_string()).show_ui(ui, |ui| {
        for u in [1, 2, 4, 8, 16, 32] {
            ui.selectable_value(unit, u, u.to_string());
        }
    });
}

/// The score to make, once everything about it has been chosen.
fn new_score(ui: &mut Ui, n: &mut NewScore, own: &mut Vec<Ensemble>, open: &mut bool) -> Option<Score> {
    field(ui, "Title", &mut n.title);
    field(ui, "Composer", &mut n.composer);
    let row = |ui: &mut Ui, label: &str, add: &mut dyn FnMut(&mut Ui)| {
        ui.horizontal(|ui| {
            let wide = (ui.available_width() * 0.3).min(130.0);
            ui.allocate_ui_with_layout(vec2(wide, 36.0), Flow::left_to_right(Align::Center), |ui| {
                ui.set_min_width(wide);
                ui.label(label);
            });
            add(ui);
        });
    };
    row(ui, "Instruments", &mut |ui| {
        let tall = ui.ctx().content_rect().height() * 0.6;
        egui::ComboBox::from_id_salt("ensemble").width(220.0).height(tall).selected_text(&n.ensemble.name).show_ui(ui, |ui| {
            let yours = (!own.is_empty()).then(|| ("Yours", own.clone()));
            for (group, list) in yours.into_iter().chain(ensembles()) {
                ui.label(RichText::new(group).small().color(theme::FAINT));
                for e in list {
                    if ui.selectable_label(n.ensemble == e, &e.name).clicked() {
                        n.ensemble = e;
                    }
                }
            }
        });
    });
    row(ui, "", &mut |ui| {
        let count = n.ensemble.instruments.len();
        if ui.button(if count == 1 { "1 instrument…".into() } else { format!("{count} instruments…") }).on_hover_text("Add, remove or rename them").clicked() {
            n.players = Some(Players::default());
        }
        if own.contains(&n.ensemble) && ui.button("Delete").on_hover_text("Delete this ensemble of yours").clicked() {
            own.retain(|e| *e != n.ensemble);
        }
    });
    row(ui, "Key", &mut |ui| {
        egui::ComboBox::from_id_salt("key").width(220.0).selected_text(Key::new(n.fifths).name()).show_ui(ui, |ui| {
            for f in -7..=7 {
                ui.selectable_value(&mut n.fifths, f, Key::new(f).name());
            }
        });
    });
    row(ui, "Time", &mut |ui| {
        time_fields(ui, &mut n.beats, &mut n.unit);
    });
    n.pickup = n.pickup.min(n.beats - 1);
    row(ui, "Pickup", &mut |ui| {
        let none = |v: f64| if v == 0.0 { "None".into() } else { format!("{v} beat{}", if v == 1.0 { "" } else { "s" }) };
        ui.add_enabled(n.beats > 1, egui::DragValue::new(&mut n.pickup).range(0..=n.beats - 1).custom_formatter(|v, _| none(v)))
            .on_hover_text("Beats before the first barline");
    });
    row(ui, "Measures", &mut |ui| {
        ui.add(egui::DragValue::new(&mut n.measures).range(1..=500));
    });
    let ok = confirm(ui, "Create")?;
    *open = false;
    ok.then(|| {
        let players = std::mem::take(&mut n.ensemble.instruments);
        let mut s = Score::new(n.title.trim(), players, n.measures, TimeSig::new(n.beats, n.unit), Key::new(n.fifths));
        s.header.composer = n.composer.trim().into();
        if n.pickup > 0 {
            // It comes before those asked for.
            s = Score::new(&s.header.title, s.parts.iter().map(|p| p.instrument.clone()).collect(), n.measures + 1, s.measures[0].time, s.measures[0].key);
            s.header.composer = n.composer.trim().into();
            s.measures[0].actual = Some(Frac::new(n.pickup.into(), n.unit.into()));
        }
        s
    })
}

/// Places in the score that have a name: rehearsal marks, changes of tempo, signs and new movements.
fn landmarks(s: &Score) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (m, i) in s.measures.iter().enumerate() {
        let mut names: Vec<String> = i.rehearsal.iter().cloned().collect();
        let marks = i.paces().into_iter().filter_map(|t| if let Pace::Mark(t) = t.kind { Some(t.text) } else { None });
        names.extend(marks.filter(|t| !t.trim().is_empty()));
        names.extend(i.segno.then(|| "Segno".into()));
        names.extend(i.coda.then(|| "Coda".into()));
        if !names.is_empty() {
            out.push((m, names.join(", ")));
        }
    }
    out
}

/// What to call a measure.
pub fn spoken(s: &Score, m: usize) -> String {
    match s.measure_number(m) {
        0 => "the pickup".into(),
        n => format!("measure {n}"),
    }
}

/// The letter after the last rehearsal mark before `m`.
fn next_mark(s: &Score, m: usize) -> String {
    let last = s.measures[..m].iter().rev().find_map(|i| i.rehearsal.as_deref());
    match last.and_then(|l| l.chars().next()) {
        Some(c @ 'A'..='Y') => ((c as u8 + 1) as char).to_string(),
        Some(_) => s.measure_number(m).to_string(),
        None => "A".into(),
    }
}
