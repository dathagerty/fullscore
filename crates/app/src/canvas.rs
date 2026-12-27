//! The score on screen: panning, zooming, selecting, and writing by touch.

use crate::editor::{Editor, GracePlace, Paper, Selection};
use crate::paint::{Camera, Painter};
use crate::playback::Playhead;
use crate::theme;
use eframe::egui::{self, Align2, Color32, FontId, Key, Mesh, PointerButton, Pos2, Rect, Sense, Shape, Ui, pos2, vec2};
use engrave::{Layout, Pt, Scene};
use score::{Base, Bend, Dur, Frac, Head, Loc, MarkId, Pitch, Playable, Score, StaffId, Tuplet, Turn};
use std::sync::Arc;

/// Width of the frozen instrument names, in points.
const GUTTER: f32 = 64.0;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
enum Gesture {
    #[default]
    Idle,
    Pan,
    /// Placing a note: where the finger landed, in the scene.
    Place { start: Pt },
    /// Dragging the selected note: its written step at the start, and steps moved so far.
    Pitch { start: Pos2, moved: i32 },
    /// Dragging the selected mark: how far it was moved before, and whether it has been since.
    Mark { start: Pos2, from: [i16; 2], begun: bool },
    /// Pulling the selected slur by its start, middle or end: how it was before.
    Bend { start: Pos2, from: Bend, by: usize, begun: bool },
    /// Pulling the selected line by its start or end: where that was.
    Line { start: Pos2, end: bool, from: Pt, begun: bool },
    /// Moving a staff down or up: how far down it was before.
    Staff { start: Pos2, from: i16, begun: bool },
    /// Two fingers, until all are lifted.
    Pinch,
}

pub struct Canvas {
    pub zoom: f32,
    /// Scene point at the top left of the window.
    offset: Pt,
    gesture: Gesture,
    /// The press may still turn out to be a tap.
    tap: Option<Pos2>,
    touch: bool,
    /// Bring the cursor into view on the next frame.
    pub reveal: bool,
    /// Whether notes out of range are in another colour.
    pub ranges: bool,
    /// Bring the cursor to the start of the window.
    pub go: bool,
    /// The selected mark is to be opened, to change what it says.
    pub opens: bool,
    /// Keep the playing position in view. Off once the user has moved it out.
    pub follow: bool,
    pub painter: Painter,
    mesh: Option<(MeshKey, Arc<Mesh>)>,
}

#[derive(PartialEq, Clone)]
struct MeshKey {
    version: u64,
    parts: Vec<usize>,
    concert: bool,
    paper: Paper,
    condensed: bool,
    ranges: bool,
    selection: Selection,
    camera: Camera,
    rect: Rect,
    width: f32,
}

/// Where a note would go, and what it would be.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Target {
    loc: Loc,
    written: Pitch,
    /// Left edge and height of the note head, in the scene.
    at: Pt,
    pos: i32,
    grace: Option<GracePlace>,
}

impl Default for Canvas {
    fn default() -> Self {
        Canvas {
            zoom: 8.0,
            offset: engrave::pt(0.0, 0.0),
            gesture: Gesture::Idle,
            tap: None,
            touch: false,
            reveal: false,
            ranges: true,
            go: false,
            opens: false,
            follow: false,
            painter: Painter::default(),
            mesh: None,
        }
    }
}

impl Canvas {
    fn camera(&self, rect: Rect) -> Camera {
        Camera { origin: rect.min - vec2(self.offset.x, self.offset.y) * self.zoom, zoom: self.zoom }
    }

    /// Back to the top left, as after opening or changing view.
    pub fn home(&mut self) {
        self.offset = engrave::pt(0.0, 0.0);
    }

    /// Zooms about a screen point.
    pub fn zoom_by(&mut self, factor: f32, about: Pos2, rect: Rect) {
        let p = self.camera(rect).to_scene(about);
        self.zoom = (self.zoom * factor).clamp(1.5, 60.0);
        let v = (about - rect.min) / self.zoom;
        self.offset = engrave::pt(p.x - v.x, p.y - v.y);
    }

    /// Zooms so that all staves, or the whole page, fit the window. Unless `whole`, stops while
    /// notes are still big enough to edit, leaving the rest to scrolling.
    pub fn fit(&mut self, ed: &mut Editor, rect: Rect, whole: bool) {
        let width = rect.width() / self.zoom;
        let wraps = ed.wraps();
        let layout = ed.layout(width);
        let pages = layout.pages();
        self.zoom = match pages.first() {
            Some(p) => (rect.height() / (p.max.y + 6.0)).min(rect.width() / (p.max.x + 6.0)),
            None if wraps => 8.0,
            None if whole => rect.height() / layout.size().y,
            None => (rect.height() / layout.size().y).clamp(6.0, 10.0),
        }
        .clamp(1.5, 60.0);
        self.home();
    }

    fn clamp(&mut self, layout: &Layout, rect: Rect) {
        let (w, h) = (rect.width() / self.zoom, rect.height() / self.zoom);
        let size = layout.size();
        let axis = |v: f32, view: f32, size: f32, slack: f32| {
            if size + slack <= view { (size - view) / 2.0 } else { v.clamp(-slack, size + slack - view) }
        };
        let paged = !layout.pages().is_empty();
        self.offset.x = if paged { axis(self.offset.x, w, size.x, 3.0) } else { self.offset.x.clamp(0.0, (size.x - w * 0.5).max(0.0)) };
        self.offset.y = if paged { axis(self.offset.y, h, size.y, 3.0) } else if size.y <= h { (size.y - h) / 2.0 } else { self.offset.y.clamp(0.0, size.y - h + 2.0) };
        if !paged && size.y <= h {
            // A few staves sit in the upper part of the window, not adrift in the middle.
            self.offset.y = self.offset.y.max(-6.0);
        }
    }

    pub fn show(&mut self, ui: &mut Ui, ed: &mut Editor, playhead: Option<Playhead>) {
        let rect = ui.available_rect_before_wrap();
        let response = ui.allocate_rect(rect, Sense::click_and_drag());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Canvas, true, "Score"));
        let pixel = 1.0 / ui.ctx().pixels_per_point();

        self.navigate(ui, &response, rect);
        let width = rect.width() / self.zoom;
        if self.reveal {
            self.reveal = false;
            self.bring_into_view(ed, width, rect);
        }
        if std::mem::take(&mut self.go) {
            let c = ed.cursor;
            let gutter = if ed.wraps() { 0.0 } else { GUTTER / self.zoom };
            if let Some(line) = ed.layout(width).line_at(c.measure, 0.0) {
                self.offset.x = if ed.wraps() { 0.0 } else { line.min.x - gutter - 6.0 };
                if ed.wraps() || ed.paper == Paper::Pages {
                    self.offset.y = line.min.y - 8.0;
                }
            }
            self.bring_into_view(ed, width, rect);
        }
        if let Some(p) = playhead.filter(|p| p.moving) {
            self.turn_to(ed, width, rect, p);
        }
        self.clamp(ed.layout(width), rect);

        let hover = self.interact(ui, &response, rect, ed);
        // An edit just made shows in this frame, not the next.
        ed.layout(width);
        let cam = self.camera(rect);

        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, if ed.paper == Paper::Pages { theme::DESK } else { theme::PAPER });
        for page in ed.layout(width).pages() {
            let r = Rect::from_min_max(cam.to_screen(page.min), cam.to_screen(page.max));
            painter.rect_filled(r, 0.0, theme::PAPER);
        }
        self.underlay(&painter, ed, width, cam);

        let key = MeshKey {
            version: ed.doc.version(),
            parts: ed.view.parts.clone(),
            concert: ed.view.concert,
            paper: ed.paper,
            condensed: ed.is_condensed(),
            ranges: self.ranges,
            selection: ed.selection,
            camera: cam,
            rect,
            width: if ed.wraps() { width } else { 0.0 },
        };
        if self.mesh.as_ref().is_none_or(|(k, _)| *k != key) {
            let mut mesh = Mesh::default();
            let (selected, ranges) = (ed.selection, self.ranges);
            let (layout, score) = ed.laid_out(width);
            let scene = layout.draw(score, cam.view(rect));
            self.painter.scene(&scene, cam, pixel, &mut mesh, |i| ink(i, selected, score, ranges));
            self.mesh = Some((key, Arc::new(mesh)));
        }
        if let Some((_, mesh)) = &self.mesh {
            painter.add(Shape::Mesh(mesh.clone()));
        }

        // Breaks that were asked for, which aren't printed.
        for (at, turn) in ed.layout(width).turns() {
            let c = cam.to_screen(at) + vec2(3.0, -2.0) * cam.zoom.min(12.0);
            let k = cam.zoom.clamp(3.0, 12.0) * 0.8;
            let arrow = [vec2(1.0, -1.0), vec2(1.0, 0.4), vec2(-1.0, 0.4)].map(|v| c + v * k).to_vec();
            let head = [vec2(-0.4, -0.2), vec2(-1.0, 0.4), vec2(-0.4, 1.0)].map(|v| c + v * k).to_vec();
            for line in [arrow, head] {
                painter.add(Shape::line(line, (1.5, theme::ACCENT)));
            }
            if turn == Turn::Page {
                let sheet = Rect::from_center_size(c, vec2(3.4, 4.0) * k);
                painter.rect_stroke(sheet, 2.0, (1.5, theme::ACCENT), egui::StrokeKind::Middle);
            }
        }

        if let Some(p) = ed.staff_to_move().and_then(|(s, m)| ed.layout(width).staff_handle(s, m)) {
            let (c, k) = (cam.to_screen(p), if self.touch { 11.0 } else { 8.0 });
            painter.circle(c, k, theme::PAPER, (1.5, theme::ACCENT));
            for up in [-1.0, 1.0] {
                let arrow = [vec2(-0.35, 0.2), vec2(0.0, 0.6), vec2(0.35, 0.2)].map(|v| c + vec2(v.x, v.y * up) * k).to_vec();
                painter.add(Shape::line(arrow, (1.5, theme::ACCENT)));
            }
        }
        for (_, p) in handles(ed, width) {
            painter.circle(cam.to_screen(p), if self.touch { 6.0 } else { 4.0 }, theme::PAPER, (1.5, theme::ACCENT));
        }

        if ed.writing {
            self.cursor(&painter, ed, width, cam);
        }
        if let Some(line) = playhead.and_then(|p| ed.layout(width).line_at(p.measure, p.at)) {
            let line = Rect::from_min_max(cam.to_screen(line.min), cam.to_screen(line.max));
            painter.rect_filled(line.expand2(vec2(5.0, 0.0)), 5.0, theme::PLAYING.gamma_multiply(0.18));
            painter.rect_filled(line.expand2(vec2(1.25, 0.0)), 1.0, theme::PLAYING);
        }
        if let Some(t) = hover {
            self.ghost(&painter, ed, cam, pixel, t);
        }
        self.gutter(&painter, ed, width, cam, rect);
        if let (Some(t), Gesture::Place { .. }, true) = (hover, self.gesture, self.touch) {
            self.loupe(ui, ed, width, rect, pixel, t);
        }
    }

    fn navigate(&mut self, ui: &Ui, response: &egui::Response, rect: Rect) {
        if let Some(t) = ui.ctx().multi_touch().filter(|t| t.num_touches >= 2) {
            if self.gesture != Gesture::Pinch {
                self.gesture = Gesture::Pinch;
                self.tap = None;
            }
            self.zoom_by(t.zoom_delta, t.center_pos, rect);
            self.pan(t.translation_delta);
            return;
        }
        if self.gesture == Gesture::Pinch && !ui.input(|i| i.any_touches() || i.pointer.any_down()) {
            self.gesture = Gesture::Idle;
        }
        if response.contains_pointer() {
            let (scroll, zoom, at) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.pointer.hover_pos()));
            if zoom != 1.0
                && let Some(at) = at
            {
                self.zoom_by(zoom, at, rect);
            } else {
                self.pan(scroll);
            }
            let middle = ui.input(|i| i.pointer.button_down(PointerButton::Middle));
            if middle {
                self.pan(ui.input(|i| i.pointer.delta()));
            }
        }
    }

    fn pan(&mut self, by: egui::Vec2) {
        if by != egui::Vec2::ZERO {
            self.follow = false;
        }
        self.offset.x -= by.x / self.zoom;
        self.offset.y -= by.y / self.zoom;
    }

    /// Handles one pointer. Returns where a note would go, if that should be shown.
    fn interact(&mut self, ui: &Ui, response: &egui::Response, rect: Rect, ed: &mut Editor) -> Option<Target> {
        let width = rect.width() / self.zoom;
        let cam = self.camera(rect);
        let (pressed, released, down, shift) = ui.input(|i| {
            (i.pointer.primary_pressed(), i.pointer.primary_released(), i.pointer.primary_down(), i.modifiers.shift)
        });
        let pointer = ui.input(|i| i.pointer.interact_pos());
        if pressed && response.contains_pointer() && self.gesture != Gesture::Pinch {
            let at = pointer?;
            self.touch = ui.input(|i| i.any_touches());
            self.tap = Some(at);
            self.gesture = if ed.writing {
                Gesture::Place { start: cam.to_scene(at) }
            } else {
                Gesture::Idle
            };
        }
        // Lifting a finger outside the canvas, or losing it to the system, cancels.
        if !down && !released {
            if self.gesture != Gesture::Pinch {
                self.gesture = Gesture::Idle;
            }
            self.tap = None;
            let mouse = pointer.filter(|_| ed.writing && !self.touch && response.contains_pointer());
            return mouse.and_then(|p| target(ed, width, cam.to_scene(p)));
        }
        let at = pointer?;

        match self.gesture {
            Gesture::Pinch => None,
            Gesture::Place { start } => {
                let aim = target(ed, width, self.geared(start, cam.to_scene(at)));
                if released {
                    self.gesture = Gesture::Idle;
                    self.tap = None;
                    match aim.filter(|_| rect.contains(at)) {
                        Some(Target { grace: Some(g), written, .. }) => ed.write_grace(g, written),
                        Some(t) => ed.write(t.loc, t.written),
                        None => {}
                    }
                    return None;
                }
                aim
            }
            Gesture::Pitch { start, moved } => {
                let steps = ((start.y - at.y) / (self.zoom * 0.5).max(7.0)).round() as i32;
                if steps != moved {
                    ed.step(steps - moved);
                    self.gesture = Gesture::Pitch { start, moved: steps };
                }
                if released {
                    self.gesture = Gesture::Idle;
                    self.tap = None;
                }
                None
            }
            Gesture::Mark { start, from, begun } => {
                let by = (at - start) / self.zoom * 10.0;
                // It is drawn to the place it would have by itself.
                let near = |x: f32| if x.abs() < 2.5 { 0 } else { x.round().clamp(-9999.0, 9999.0) as i16 };
                let to = [near(f32::from(from[0]) + by.x), near(f32::from(from[1]) - by.y)];
                let begun = ed.move_mark_to(to, begun) || begun;
                self.gesture = Gesture::Mark { start, from, begun };
                if released {
                    self.gesture = Gesture::Idle;
                    self.tap = None;
                }
                None
            }
            Gesture::Bend { start, from, by, begun } => {
                let d = (at - start) / self.zoom * 10.0;
                let near = |x: f32| x.round().clamp(-9999.0, 9999.0) as i16;
                let add = |p: [i16; 2]| [near(f32::from(p[0]) + d.x), near(f32::from(p[1]) - d.y)];
                let to = match by {
                    0 => Bend { start: add(from.start), ..from },
                    1 => Bend { middle: near(f32::from(from.middle) - d.y), ..from },
                    _ => Bend { end: add(from.end), ..from },
                };
                let begun = ed.bend_slur_to(to, begun) || begun;
                self.gesture = Gesture::Bend { start, from, by, begun };
                if released {
                    self.gesture = Gesture::Idle;
                    self.tap = None;
                }
                None
            }
            Gesture::Line { start, end, from, begun } => {
                let d = (at - start) / self.zoom;
                let to = engrave::pt(from.x + d.x, from.y + d.y);
                let staff = ed.line_selected().map(|l| l.0.staff);
                let (layout, score) = ed.laid_out(width);
                let to = staff.and_then(|s| layout.moment_near(score, s, to));
                let begun = to.is_some_and(|to| ed.pull_line_to(end, to, begun)) || begun;
                self.gesture = Gesture::Line { start, end, from, begun };
                if released {
                    self.gesture = Gesture::Idle;
                    self.tap = None;
                }
                None
            }
            Gesture::Staff { start, from, begun } => {
                let to = (f32::from(from) + (at.y - start.y) / self.zoom * 10.0).round().clamp(-9999.0, 9999.0) as i16;
                let begun = ed.move_staff_to(if to.abs() < 3 { 0 } else { to }, begun) || begun;
                self.gesture = Gesture::Staff { start, from, begun };
                if released {
                    self.gesture = Gesture::Idle;
                    self.tap = None;
                }
                None
            }
            Gesture::Idle | Gesture::Pan => {
                let start = self.tap.or((self.gesture == Gesture::Pan).then_some(at))?;
                if released {
                    let tapped = self.tap.take().is_some() && self.gesture == Gesture::Idle;
                    self.gesture = Gesture::Idle;
                    if tapped {
                        self.select(ed, width, cam.to_scene(at), shift, response.double_clicked());
                    }
                    return None;
                }
                let slop = if self.touch { 8.0 } else { 4.0 };
                if self.gesture == Gesture::Idle && (at - start).length() > slop {
                    let p = cam.to_scene(start);
                    let reach = self.reach();
                    let hit = ed.layout(width).pick(p, reach);
                    let own = matches!((hit, ed.selection), (Some(h), Selection::Note(s)) if h == s && s.pitch.is_some());
                    let mark = ed.mark().filter(|m| ed.layout(width).pick_mark(p, reach) == Some(*m)).and_then(|_| ed.mark_moved());
                    let pulled = ed.slur_bend().and_then(|from| Some((from, handle(ed, width, p, reach.max(8.0 / self.zoom))?)));
                    let held = ed.staff_to_move().and_then(|(s, m)| ed.layout(width).staff_handle(s, m));
                    let held = held.filter(|h| (h.x - p.x).hypot(h.y - p.y) <= reach.max(8.0 / self.zoom)).and_then(|_| ed.staff_moved());
                    let line = line_end(ed, width, p, reach.max(8.0 / self.zoom));
                    self.gesture = match mark {
                        _ if let Some((end, from)) = line => Gesture::Line { start, end, from, begun: false },
                        _ if let Some(from) = held => Gesture::Staff { start, from, begun: false },
                        _ if let Some((from, by)) = pulled => Gesture::Bend { start, from, by, begun: false },
                        Some(from) => Gesture::Mark { start, from, begun: false },
                        None if own => Gesture::Pitch { start, moved: 0 },
                        None => Gesture::Pan,
                    };
                    self.tap = None;
                }
                if self.gesture == Gesture::Pan {
                    self.pan(ui.input(|i| i.pointer.delta()));
                }
                None
            }
        }
    }

    /// How far from a note a press still counts, in staff spaces.
    fn reach(&self) -> f32 {
        let points = if self.touch { 20.0 } else { 6.0 };
        (points / self.zoom).clamp(0.6, 3.0)
    }

    /// When the staff is too small to aim at with a fingertip, the target moves more slowly than
    /// the finger, so that every line and space can still be reached.
    fn geared(&self, start: Pt, now: Pt) -> Pt {
        let gear = if self.touch { (self.zoom / 18.0).clamp(0.2, 1.0) } else { 1.0 };
        engrave::pt(start.x + (now.x - start.x) * gear, start.y + (now.y - start.y) * gear)
    }

    /// In a condensed score a tap selects all of a measure, to play from there, and two go to where
    /// it can be changed.
    fn select_condensed(&mut self, ed: &mut Editor, width: f32, p: Pt, extend: bool, double: bool) {
        let layout = ed.layout(width);
        let Some(place) = layout.locate(p) else { return };
        let part = layout.source(place.staff.part);
        if double {
            ed.show_part(None);
            ed.select_measure(StaffId { part, ..place.staff }, place.measure, false);
            self.go = true;
            return;
        }
        let staves = ed.view.staves(ed.score());
        let (Some(first), Some(last)) = (staves.first(), staves.last()) else { return };
        if !extend {
            ed.select_measure(*first, place.measure, false);
        }
        ed.select_measure(*last, place.measure, true);
    }

    fn select(&mut self, ed: &mut Editor, width: f32, p: Pt, extend: bool, double: bool) {
        if ed.is_condensed() {
            return self.select_condensed(ed, width, p, extend, double);
        }
        let reach = self.reach();
        let one = !extend && !ed.extend;
        let layout = ed.layout(width);
        // A note right under the pointer comes first, then marks, then notes nearby.
        let mark = layout.pick_mark(p, reach * 0.5).filter(|_| one);
        let words = layout.pick_syllable(p, reach * 0.3).filter(|_| one && mark.is_none());
        let hit = layout.pick(p, if mark.is_some() || words.is_some() { 0.8 } else { reach });
        let place = layout.locate(p);
        if let (None, Some(id)) = (hit, mark) {
            ed.selection = match id {
                MarkId::Direction(id) => Selection::Direction(id),
                MarkId::Dynamic(l) => Selection::Dynamic(l),
                MarkId::Slur(id) => Selection::Slur(id),
                MarkId::Heading(id) => Selection::Heading(id),
            };
            self.opens = double;
        } else if let (None, Some((loc, verse))) = (hit, words) {
            // The first tap selects the note, and the next opens its words.
            if matches!(ed.selection, Selection::Note(e) if e.loc == loc) {
                ed.sing_at(loc, verse);
            } else {
                let top = ed.score().event(loc).and_then(score::Event::top);
                ed.select(engrave::Elem::new(loc, top), false);
            }
        } else if let Some(e) = hit {
            ed.select(e, extend);
        } else if let Some(place) = place.filter(|pl| (-7..=15).contains(&pl.pos)) {
            ed.select_measure(place.staff, place.measure, extend);
            if double {
                ed.start_writing();
            }
        } else {
            ed.selection = Selection::None;
        }
    }

    fn bring_into_view(&mut self, ed: &mut Editor, width: f32, rect: Rect) {
        let c = ed.cursor;
        let zoom = self.zoom;
        let gutter = if ed.wraps() { 0.0 } else { GUTTER / zoom };
        let condensed = ed.is_condensed();
        let layout = ed.layout(width);
        let Some(x) = layout.x_of(c.measure, c.at) else { return };
        // A staff left out for being empty comes back when written on: show where that will be.
        let system = || layout.line_at(c.measure, 0.0).map(|r| r.min.y);
        let Some(y) = layout.staff_top(c.staff, c.measure).filter(|_| !condensed).or_else(system) else { return };
        let (w, h) = (rect.width() / zoom, rect.height() / zoom);
        if x < self.offset.x + gutter + 4.0 || x > self.offset.x + w - 8.0 {
            self.offset.x = x - gutter - (w - gutter) * 0.3;
        }
        if y < self.offset.y + 4.0 || y > self.offset.y + h - 9.0 {
            self.offset.y = y - h * 0.4;
        }
    }

    /// Turns the page when playing reaches the edge of the window.
    fn turn_to(&mut self, ed: &mut Editor, width: f32, rect: Rect, p: Playhead) {
        let gutter = if ed.wraps() { 0.0 } else { GUTTER / self.zoom };
        let one_system = !ed.wraps() && ed.paper == Paper::Scroll;
        let Some(line) = ed.layout(width).line_at(p.measure, p.at) else { return };
        let (w, h) = (rect.width() / self.zoom, rect.height() / self.zoom);
        let x = line.min.x - self.offset.x;
        let (top, bottom) = (line.min.y - self.offset.y, line.max.y - self.offset.y);
        let across = (gutter..w).contains(&x);
        // A system taller than the window is in view when it fills most of it.
        let down = bottom.min(h) - top.max(0.0) >= (bottom - top).min(h * 0.6) - 0.01;
        if across && (down || one_system) {
            self.follow = true;
        } else if !self.follow {
            return;
        }
        if !ed.wraps() && (x < gutter || x > w - (w * 0.06).min(4.0)) {
            self.offset.x = line.min.x - gutter - (w - gutter) * 0.1;
        }
        if !one_system && !down {
            self.offset.y = line.min.y - 3.0;
        }
    }

    /// Selected measures, behind the notes.
    fn underlay(&self, painter: &egui::Painter, ed: &mut Editor, width: f32, cam: Camera) {
        let Selection::Measures { .. } = ed.selection else { return };
        let Some((mut staves, measures)) = ed.block() else { return };
        let condensed = ed.is_condensed();
        let layout = ed.layout(width);
        if condensed {
            staves = layout.staves().to_vec();
        }
        let mut boxes: Vec<engrave::Rect> = Vec::new();
        for m in measures {
            // Pages may leave some out.
            let mut shown = staves.iter().filter_map(|s| layout.measure_rect(*s, m));
            let Some(a) = shown.next() else { continue };
            let b = shown.next_back().unwrap_or(a);
            match boxes.last_mut() {
                Some(r) if r.min.y == a.min.y - 1.0 && (r.max.x - a.min.x).abs() < 0.01 => r.max.x = b.max.x,
                _ => boxes.push(engrave::Rect::new(a.min.x, a.min.y - 1.0, b.max.x, b.max.y + 1.0)),
            }
        }
        for r in boxes {
            let r = Rect::from_min_max(cam.to_screen(r.min), cam.to_screen(r.max));
            painter.rect(r, 3.0, theme::ACCENT.gamma_multiply(0.14), (1.5, theme::ACCENT), egui::StrokeKind::Inside);
        }
    }

    fn cursor(&self, painter: &egui::Painter, ed: &mut Editor, width: f32, cam: Camera) {
        let c = ed.cursor;
        let layout = ed.layout(width);
        let (Some(x), Some(y)) = (layout.x_of(c.measure, c.at), layout.staff_top(c.staff, c.measure)) else { return };
        let color = theme::voice(c.voice);
        let a = cam.to_screen(engrave::pt(x - 0.3, y - 1.5));
        let b = cam.to_screen(engrave::pt(x + 1.5, y + 5.5));
        painter.rect_filled(Rect::from_min_max(a, b), 2.0, color.gamma_multiply(0.22));
        painter.rect_filled(Rect::from_min_max(a, pos2(a.x + 2.0, b.y)), 0.0, color);
    }

    fn ghost_scene(&self, ed: &Editor, t: Target) -> Scene {
        let small = t.grace.is_some();
        // Without its stroke, but as long as it will be.
        let dur = if small { Dur::new(Base::Eighth) } else { ed.dur };
        let i = ed.instrument(t.loc);
        engrave::ghost(engrave::Ghost {
            at: t.at,
            pos: t.pos,
            dur,
            is_rest: ed.rest && !small,
            alter: ed.accidental.filter(|_| !i.is_kit()).map(|_| t.written.alter),
            small,
            head: i.drum(t.written).map_or(Head::Normal, |d| d.head),
            lines: i.lines,
        })
    }

    fn ghost(&mut self, painter: &egui::Painter, ed: &Editor, cam: Camera, pixel: f32, t: Target) {
        let mut mesh = Mesh::default();
        let color = theme::voice(ed.cursor.voice).gamma_multiply(0.8);
        let scene = self.ghost_scene(ed, t);
        self.painter.scene(&scene, cam, pixel, &mut mesh, |_| color);
        painter.add(Shape::mesh(mesh));
    }

    /// A magnified view of the target above the fingertip that hides it.
    fn loupe(&mut self, ui: &Ui, ed: &mut Editor, width: f32, rect: Rect, pixel: f32, t: Target) {
        let Some(finger) = ui.input(|i| i.pointer.interact_pos()) else { return };
        let size = vec2(210.0f32.min(rect.width() - 24.0), 190.0);
        let mut center = finger - vec2(0.0, size.y * 0.5 + 64.0);
        if center.y - size.y / 2.0 < rect.top() + 8.0 {
            // No room above: go beside the finger instead, on the roomier side.
            let side = if finger.x > rect.center().x { -1.0 } else { 1.0 };
            center = pos2(finger.x + side * (size.x * 0.5 + 56.0), rect.top() + 8.0 + size.y / 2.0);
        }
        let half = size / 2.0 + vec2(8.0, 8.0);
        center = center.clamp(rect.min + half, rect.max - half);
        let frame = Rect::from_center_size(center, size);
        let painter = ui.painter_at(rect);
        painter.rect_filled(frame.translate(vec2(0.0, 3.0)).expand(3.0), 18.0, Color32::from_black_alpha(50));
        painter.rect(frame, 16.0, theme::PAPER, (2.0, theme::voice(ed.cursor.voice)), egui::StrokeKind::Outside);

        let view = Rect::from_min_max(frame.min, frame.max - vec2(0.0, 34.0)).shrink(3.0);
        let zoom = self.zoom.max(15.0);
        let focus = vec2(t.at.x + 0.6, t.at.y);
        let cam = Camera { origin: view.center() - focus * zoom, zoom };
        let (layout, score) = ed.laid_out(width);
        let scene = layout.draw(score, cam.view(view));
        let mut mesh = Mesh::default();
        self.painter.scene(&scene, cam, pixel, &mut mesh, |_| theme::INK);
        let color = theme::voice(ed.cursor.voice);
        let ghost = self.ghost_scene(ed, t);
        self.painter.scene(&ghost, cam, pixel, &mut mesh, |_| color);
        painter.with_clip_rect(view).add(Shape::mesh(mesh));

        let drum = || ed.instrument(t.loc).drum(t.written).map(|d| d.name.clone());
        let what = if ed.rest { "Rest".into() } else { drum().unwrap_or_else(|| pitch_name(t.written)) };
        let place = match t.grace {
            Some(g) if g.id.after => "grace note after".into(),
            Some(_) => "grace note".into(),
            None => beat_name(ed.score(), t.loc),
        };
        let text = format!("{what}  ·  {place}");
        let at = pos2(frame.center().x, frame.max.y - 18.0);
        painter.text(at, Align2::CENTER_CENTER, text, FontId::proportional(16.0), theme::INK);
    }

    /// Instrument names stay in sight while an endless score scrolls sideways.
    fn gutter(&self, painter: &egui::Painter, ed: &mut Editor, width: f32, cam: Camera, rect: Rect) {
        if ed.paper != Paper::Scroll || ed.wraps() {
            return;
        }
        let staves = ed.layout(width).staves().to_vec();
        let tops = ed.layout(width).staff_tops().to_vec();
        let names_end = ed.layout(width).measure_rect(staves[0], 0).map_or(0.0, |r| r.min.x);
        if cam.to_screen(engrave::pt(names_end, 0.0)).x > rect.left() + GUTTER * 0.5 {
            return;
        }
        // The names of what is played where the strip ends.
        let edge = |r: engrave::Rect| cam.to_screen(engrave::pt(r.max.x, 0.0)).x > rect.left() + GUTTER;
        let layout = ed.layout(width);
        let first = (0..).map_while(|m| layout.measure_rect(staves[0], m)).take_while(|r| !edge(*r)).count();
        let first = first.min(ed.score().measures.len() - 1);
        let strip = Rect::from_min_size(rect.min, vec2(GUTTER, rect.height()));
        painter.rect_filled(strip, 0.0, theme::PAPER);
        painter.vline(strip.right(), strip.y_range(), (1.0, theme::RULE));
        let size = (self.zoom * 1.9).clamp(8.0, 13.0);
        for (i, (id, y)) in staves.iter().zip(&tops).enumerate() {
            if id.staff > 0 {
                continue;
            }
            let last = staves[i..].iter().take_while(|s| s.part == id.part).count() - 1;
            let mid = (y + tops[i + last]) / 2.0 + 2.0;
            let at = pos2(strip.right() - 7.0, cam.to_screen(engrave::pt(0.0, mid)).y);
            let name = &ed.score().parts[id.part].at(first).short;
            painter.text(at, Align2::RIGHT_CENTER, name, FontId::proportional(size), theme::INK);
        }
    }

    /// Whether the user is in the middle of a drag, so shortcuts should wait.
    pub fn busy(&self) -> bool {
        self.gesture != Gesture::Idle
    }
}

fn target(ed: &mut Editor, width: f32, p: Pt) -> Option<Target> {
    let (voice, dur, grace) = (ed.cursor.voice, ed.dur, ed.grace);
    let (layout, score) = ed.laid_out(width);
    let place = layout.locate(p).filter(|pl| (-16..=24).contains(&pl.pos))?;
    if grace {
        let (g, x) = ed.grace_place(width, place.staff, place.measure, p.x)?;
        let (layout, score) = ed.laid_out(width);
        let (top, step) = (layout.staff_top(place.staff, place.measure)?, place.written_diatonic(score, g.loc.at));
        let written = ed.written_at(g.loc, Some(g.id), step);
        let pos = shown_at(ed, g.loc, place.pos, step, written);
        return Some(Target { loc: g.loc, written, at: engrave::pt(x - 0.4, top + pos as f32 / 2.0), pos, grace: Some(g) });
    }
    let loc = place.snap(layout, score, voice, dur)?;
    let (x, top) = (layout.x_of(loc.measure, loc.at)?, layout.staff_top(loc.staff, loc.measure)?);
    let step = place.written_diatonic(score, loc.at);
    let written = ed.written_at(loc, None, step);
    let pos = if ed.rest { place.pos } else { shown_at(ed, loc, place.pos, step, written) };
    Some(Target { loc, written, at: engrave::pt(x, top + pos as f32 / 2.0), pos, grace: None })
}

/// Where the selected slur can be pulled: its start (0), middle (1) and end (2). One that goes on
/// from line to line has a middle on each.
fn handles(ed: &mut Editor, width: f32) -> Vec<(usize, Pt)> {
    if let Some((id, _)) = ed.line_selected() {
        let ends = ed.layout(width).line_ends(id);
        return ends.into_iter().flatten().enumerate().map(|(i, p)| (2 * i, p)).collect();
    }
    let Selection::Slur(id) = ed.selection else { return vec![] };
    let mut out = Vec::new();
    for (_, c, ends) in ed.layout(width).slurs().filter(|s| s.0 == id) {
        out.push((1, engrave::bezier(&c, 0.5)));
        out.extend(ends[0].then_some((0, c[0])));
        out.extend(ends[1].then_some((2, c[3])));
    }
    out
}

/// The one of them under a point.
fn handle(ed: &mut Editor, width: f32, p: Pt, reach: f32) -> Option<usize> {
    let all = handles(ed, width).into_iter().map(|(i, h)| (i, (h.x - p.x).hypot(h.y - p.y)));
    all.filter(|h| h.1 <= reach).min_by(|a, b| a.1.total_cmp(&b.1)).map(|h| h.0)
}

/// The end of the selected line under a point: whether it is the last, and where it is. What is
/// between them stays free to move all of it.
fn line_end(ed: &mut Editor, width: f32, p: Pt, reach: f32) -> Option<(bool, Pt)> {
    let (id, _) = ed.line_selected()?;
    let [a, b] = ed.layout(width).line_ends(id)?;
    let level = (a.y - b.y).abs() < 1.0;
    let near = |e: Pt, inward: f32| {
        let within = (p.x - e.x) * inward;
        let most = if level && within > 0.0 { reach.min((b.x - a.x) / 3.0) } else { reach };
        let far = (e.x - p.x).hypot(e.y - p.y);
        (far <= most).then_some(far)
    };
    match (near(a, 1.0), near(b, -1.0)) {
        (None, None) => None,
        (Some(x), Some(y)) if x < y => Some((false, a)),
        (Some(_), None) => Some((false, a)),
        _ => Some((true, b)),
    }
}

/// Percussion has only some places to be, so what is under a finger may not be where it points.
fn shown_at(ed: &Editor, loc: Loc, pos: i32, step: i32, written: Pitch) -> i32 {
    if ed.instrument(loc).is_kit() { pos + step - written.diatonic() } else { pos }
}

/// The colour of something in the score, which can say which notes are out of range.
fn ink(item: &engrave::Item, selected: Selection, score: &Score, ranges: bool) -> Color32 {
    if let Some(m) = item.mark {
        let on = match selected {
            Selection::Direction(id) => m == id.into(),
            Selection::Dynamic(l) => m == MarkId::Dynamic(l),
            Selection::Slur(id) => m == MarkId::Slur(id),
            Selection::Heading(id) => m == MarkId::Heading(id),
            _ => false,
        };
        return if on { theme::ACCENT } else { theme::INK };
    }
    let Some(e) = item.elem else { return theme::INK };
    // One rest may stand for those of every voice.
    let of = |voice: usize| {
        let shared = || score.event(e.loc).is_some_and(score::Event::is_rest) && score::shared_rests(&score.shown(e.loc.staff, e.loc.measure)).contains(&e.loc.at);
        e.loc.voice == voice || e.pitch.is_none() && shared()
    };
    let on = match selected {
        Selection::Note(s) => (s == e || s == engrave::Elem { loc: Loc { voice: s.loc.voice, ..e.loc }, ..e } && of(s.loc.voice)).then_some(s.loc.voice),
        Selection::Span { from, to } => {
            let key = |l: Loc| (l.measure, l.at);
            (e.loc.staff == from.staff && (key(from)..=key(to)).contains(&key(e.loc)) && of(from.voice)).then_some(from.voice)
        }
        _ => None,
    };
    if let Some(voice) = on {
        return theme::voice(voice);
    }
    let reach = || {
        let p = e.pitch.filter(|_| ranges)?;
        Some(score.parts.get(e.loc.staff.part)?.at(e.loc.measure).reaches(score.event(e.loc)?, p))
    };
    match reach() {
        Some(Playable::Beyond) => theme::BEYOND,
        Some(Playable::Extreme) => theme::EXTREME,
        _ => theme::INK,
    }
}

pub fn pitch_name(p: Pitch) -> String {
    let acc = ["𝄫", "♭", "", "♯", "×"][(p.alter.clamp(-2, 2) + 2) as usize];
    format!("{}{acc}{}", p.step.letter(), p.octave)
}

/// "beat 2½": beats as counted from the time signature's lower number.
pub fn beat_name(score: &Score, loc: Loc) -> String {
    let unit = Frac::new(1, score.measures[loc.measure].time.unit.into());
    let beats = loc.at / unit;
    let whole = beats.num() / beats.den();
    let part = match (beats.num() % beats.den(), beats.den()) {
        (0, _) => String::new(),
        (1, 2) => "½".into(),
        (1, 4) => "¼".into(),
        (3, 4) => "¾".into(),
        (1, 3) => "⅓".into(),
        (2, 3) => "⅔".into(),
        (n, d) => format!(" {n}/{d}"),
    };
    format!("beat {}{part}", whole + 1)
}

/// Keyboard shortcuts, following MuseScore where it has one.
pub fn shortcuts(ui: &Ui, ed: &mut Editor, canvas: &mut Canvas) {
    // Keys struck between two frames are taken one by one, each with the text it gave, so that a
    // quick run of notes stays in order.
    let events = ui.input_mut(|i| std::mem::take(&mut i.events));
    let mut left = Vec::new();
    for strokes in events.chunk_by(|_, e| !matches!(e, egui::Event::Key { pressed: true, .. })) {
        ui.input_mut(|i| i.events = strokes.to_vec());
        shortcut(ui, ed, canvas);
        left.append(&mut ui.input_mut(|i| std::mem::take(&mut i.events)));
    }
    ui.input_mut(|i| i.events = left);
}

fn shortcut(ui: &Ui, ed: &mut Editor, canvas: &mut Canvas) {
    use egui::Modifiers as M;
    let hit = |m: M, k: Key| ui.input_mut(|i| i.consume_key(m, k));
    if hit(M::COMMAND | M::SHIFT, Key::Z) || hit(M::COMMAND, Key::Y) {
        ed.redo();
    }
    if hit(M::COMMAND, Key::Z) {
        ed.undo();
    }
    let events = ui.input(|i| i.events.clone());
    // As typed where the system says, else by place on the keyboard.
    let typed = |t: &str| events.iter().any(|e| matches!(e, egui::Event::Text(x) if x == t));
    let (less, more) = (hit(M::SHIFT, Key::Comma), hit(M::SHIFT, Key::Period));
    if typed("<") || less {
        ed.hairpin(score::Hairpin::Crescendo);
    }
    if typed(">") || more {
        ed.hairpin(score::Hairpin::Diminuendo);
    }
    for e in events {
        match e {
            egui::Event::Copy => {
                ed.copy();
            }
            egui::Event::Cut => ed.cut(),
            egui::Event::Paste(_) => ed.paste(),
            _ => {}
        }
    }
    if matches!(ed.selection, Selection::Heading(_) | Selection::Direction(_)) && hit(M::NONE, Key::Enter) {
        canvas.opens = true;
    }
    if hit(M::NONE, Key::R) {
        ed.repeat();
    }
    if hit(M::COMMAND, Key::A) {
        ed.select_all();
    }
    if hit(M::NONE, Key::N) {
        if ed.writing { ed.stop_writing() } else { ed.start_writing() }
        canvas.reveal = ed.writing;
    }
    if hit(M::NONE, Key::Escape) {
        if ed.writing { ed.stop_writing() } else { ed.selection = Selection::None }
    }
    // Before the lengths, which don't mind Alt.
    for (k, f) in [Key::Num0, Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].into_iter().zip(score::Finger::ALL) {
        if hit(M::ALT, k) {
            ed.set_finger(Some(f));
            canvas.reveal = true;
        }
    }
    for (k, b) in [
        (Key::Num1, Base::N64), (Key::Num2, Base::N32), (Key::Num3, Base::N16), (Key::Num4, Base::Eighth),
        (Key::Num5, Base::Quarter), (Key::Num6, Base::Half), (Key::Num7, Base::Whole),
    ] {
        if hit(M::NONE, k) {
            ed.set_base(b);
        }
    }
    for (k, n) in [
        (Key::Num2, 2), (Key::Num3, 3), (Key::Num4, 4), (Key::Num5, 5), (Key::Num6, 6), (Key::Num7, 7), (Key::Num8, 8), (Key::Num9, 9),
    ] {
        if hit(M::COMMAND, k) {
            ed.set_tuplet(Some(Tuplet::usual(n)).filter(|t| ed.dur.tuplet != Some(*t)));
        }
    }
    if hit(M::NONE, Key::Slash) {
        if ed.writing { ed.toggle_grace() } else { ed.add_grace(false) }
    }
    if hit(M::NONE, Key::Period) {
        ed.toggle_dot();
    }
    if hit(M::NONE, Key::J) {
        ed.respell();
    }
    if hit(M::NONE, Key::X) {
        ed.flip();
    }
    if hit(M::NONE, Key::T) {
        ed.tie();
    }
    if hit(M::NONE, Key::S) {
        ed.slur();
    }
    if hit(M::NONE, Key::Plus) || hit(M::NONE, Key::Equals) {
        ed.accidental(1);
    }
    if hit(M::NONE, Key::Minus) {
        ed.accidental(-1);
    }
    let vertical = |m| i32::from(hit(m, Key::ArrowUp)) - i32::from(hit(m, Key::ArrowDown));
    // Before the same without Shift, which would take it too.
    let across = vertical(M::COMMAND | M::SHIFT);
    if across != 0 {
        ed.cross(-across as i8);
    }
    let octaves = vertical(M::COMMAND);
    let staves = vertical(M::ALT);
    let semitones = vertical(M::NONE);
    if octaves != 0 {
        ed.octave(octaves);
    }
    if semitones != 0 {
        ed.semitone(semitones);
    }
    if staves != 0 {
        ed.move_staff(-staves);
        canvas.reveal = true;
    }
    let sideways = i32::from(hit(M::NONE, Key::ArrowRight)) - i32::from(hit(M::NONE, Key::ArrowLeft));
    if sideways != 0 {
        if ed.writing { ed.move_cursor(sideways) } else { ed.select_beside(sideways) }
        canvas.reveal = true;
    }
    if ed.writing {
        for (k, s) in [
            (Key::A, score::Step::A), (Key::B, score::Step::B), (Key::C, score::Step::C), (Key::D, score::Step::D),
            (Key::E, score::Step::E), (Key::F, score::Step::F), (Key::G, score::Step::G),
        ] {
            let stacked = hit(M::SHIFT, k);
            if stacked || hit(M::NONE, k) {
                let chord = ed.chord;
                ed.chord |= stacked;
                ed.type_step(s);
                ed.chord = chord;
                canvas.reveal = true;
            }
        }
        if hit(M::NONE, Key::Num0) {
            ed.type_rest();
            canvas.reveal = true;
        }
        if hit(M::NONE, Key::Backspace) {
            ed.backspace();
            canvas.reveal = true;
        }
    } else if hit(M::NONE, Key::Backspace) {
        ed.delete();
    }
    if hit(M::NONE, Key::Delete) {
        ed.delete();
    }
}
