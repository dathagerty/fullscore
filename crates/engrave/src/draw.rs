//! Emits shapes for the visible part of a layout.

use crate::font::{Face, music_bounds, text_width};
use crate::layout::{Flow, Layout, NAME_SIZE, System, Unit};
use crate::marks::{DASH, NOTCH, PEDAL, PedalEnd, PedalStart, SPEED, Above, HOOK, Mark, Ornate, Over, SIGN, SMALL_SIGN, Sign, WORDS, number_height, octave_height};
use crate::measure::{Beam, Knee, CHORD, CLEF_CHANGE, Chord, SUNG, Spread, StaffEng, self};
use crate::scene::{Elem, Item, MUSIC, Pt, Rect, Scene, Shape, pt};
use crate::smufl::*;
use score::*;

/// A system, and the units on the left and right of something that stands there.
type Beside<'a> = (&'a Score, &'a System, [usize; 2]);

impl Layout {
    /// Draws everything that may touch `clip`.
    pub fn draw(&self, score: &Score, clip: Rect) -> Scene {
        let mut out = Scene::default();
        for (i, s) in self.systems.iter().enumerate() {
            let more = s.marks.strayed + 4.0;
            if s.bottom + more >= clip.min.y && s.top - more <= clip.max.y {
                self.system(score, i, s, clip, &mut out);
            }
        }
        if !matches!(self.flow, Flow::Continuous) && clip.min.y < 20.0 {
            self.title(score, &mut out);
        }
        for (n, page) in self.pages().iter().enumerate().skip(1) {
            if page.intersects(&clip) {
                let x = if n % 2 == 1 { 6.0 } else { page.max.x - 6.0 };
                out.text(Face::Roman, &(n + 1).to_string(), x, page.min.y + 4.5, 2.4, 0.5);
            }
        }
        out
    }

    fn title(&self, score: &Score, out: &mut Scene) {
        let (h, width) = (&score.header, self.size().x);
        let top = if let Flow::Pages { margin, .. } = self.flow { margin } else { 2.0 };
        // Long titles shrink to fit rather than run off the page.
        let fit = |face, s: &str, size: f32| size.min(size * (width - 8.0) / text_width(face, s, size).max(1.0));
        let size = fit(Face::Roman, &h.title, 5.0).min(width / 14.0);
        out.text(Face::Roman, &h.title, width / 2.0, top + 3.0, size, 0.5);
        let sub = fit(Face::Italic, &h.subtitle, size * 0.55);
        out.text(Face::Italic, &h.subtitle, width / 2.0, top + 3.0 + size * 0.62, sub, 0.5);
        out.text(Face::Roman, &h.composer, width - top, top + 8.4, 2.3, 1.0);
        if let [part] = self.view.parts[..]
            && let Some(p) = score.parts.get(part)
        {
            let mut names: Vec<&str> = p.instruments().iter().map(|i| &i.name[..]).collect();
            names.dedup();
            out.text(Face::Roman, &names.join(", "), top, top + 8.4, 2.6, 0.0);
        }
    }

    fn system(&self, score: &Score, index: usize, s: &System, clip: Rect, out: &mut Scene) {
        let (x0, x1) = (s.left.max(clip.min.x), s.right.min(clip.max.x));
        for (row, (&y, id)) in s.staff_y.iter().zip(&s.staves).enumerate() {
            if y + 4.0 >= clip.min.y && y <= clip.max.y {
                // As far as the next instrument with other lines.
                let part = &score.parts[id.part];
                let count = |u: usize| if s.units[u].eng.staves[row].absent { 0 } else { part.at(s.units[u].measure).lines };
                let mut from = 0;
                for u in 1..=s.units.len() {
                    if u < s.units.len() && count(u) == count(from) {
                        continue;
                    }
                    let a = if from == 0 { x0 } else { s.x[from].max(x0) };
                    let b = if u == s.units.len() { x1 } else { s.x[u].min(x1) };
                    let (first, last) = lines(count(from));
                    for i in (first as i32..=last as i32).filter(|_| count(from) > 0) {
                        out.hline(a, b.max(a), y + i as f32, STAFF_LINE, None);
                    }
                    from = u;
                }
            }
        }
        if s.left >= clip.min.x - 40.0 {
            self.left_edge(score, index, s, out);
        }

        let (first, last) = (s.unit_at(clip.min.x - 6.0), s.unit_at(clip.max.x + 6.0));
        for u in first..=last {
            let unit = &s.units[u];
            let xs = unit.eng.xs(s.stretch);
            self.number(score, index, s, u, out);
            for (row, staff) in unit.eng.staves.iter().enumerate() {
                let y = s.staff_y[row];
                if y + staff.bottom >= clip.min.y - 2.0 && y + staff.top <= clip.max.y + 2.0 {
                    let before = out.items.len();
                    draw_staff(staff, unit, (s.x[u], s.x[u + 1]), y, &xs, out);
                    self.ties(s, u, row, &xs, out);
                    self.glisses(score, s, u, row, &xs, out);
                    if staff.cue {
                        // These aren't this staff's notes.
                        out.items[before..].iter_mut().for_each(|i| i.elem = None);
                    }
                }
            }
            for k in &unit.eng.knees {
                self.knee(s, u, k, &xs, out);
            }
            let info = &score.measures[unit.measure + unit.eng.span - 1];
            // A repeat that starts at once takes the barline's place.
            let taken = s.units.get(u + 1).is_some_and(|n| n.eng.repeat == Some(0.0));
            let end = (score, s, [u, (u + 1).min(s.units.len() - 1)]);
            if info.repeat_end.is_some() {
                self.repeat(end, s.x[u + 1], -1.0, true, out);
            } else if !taken || info.barline == Barline::Final {
                self.barline(end, s.x[u + 1], info.barline, out);
            }
            if let Some(dx) = unit.eng.repeat {
                let shared = dx == 0.0 && u > 0 && score.measures[unit.measure - 1].repeat_end.is_some();
                let start = (score, s, [if dx == 0.0 { u.saturating_sub(1) } else { u }, u]);
                self.repeat(start, s.x[u] + dx, 1.0, !shared, out);
            }
        }
        for (signs, y) in s.warning.iter().zip(&s.staff_y).filter(|_| s.right >= clip.min.x) {
            for f in signs {
                out.music(f.glyph, s.x[s.x.len() - 1] + f.x, y + f.y, f.scale, None);
            }
        }
        for o in s.marks.over.iter().filter(|o| o.x + o.what.width() >= clip.min.x - 2.0 && o.x <= clip.max.x + 2.0) {
            let before = out.items.len();
            self.over(s, o, out);
            out.items[before..].iter_mut().for_each(|i| i.mark = o.id.map(MarkId::Heading));
        }
        self.stretching(s, clip, out);
    }

    /// Slurs, dynamics, hairpins and words.
    fn stretching(&self, s: &System, clip: Rect, out: &mut Scene) {
        let seen = |row: usize, x0: f32, x1: f32| {
            let y = s.staff_y[row];
            x1 >= clip.min.x - 2.0
                && x0 <= clip.max.x + 2.0
                && y + s.marks.bottom[row] + s.marks.strayed >= clip.min.y - 2.0
                && y + s.marks.top[row] - s.marks.strayed <= clip.max.y + 2.0
        };
        for l in s.marks.slurs.iter().filter(|l| seen(l.row, l.curve[0].x, l.curve[3].x)) {
            let p = l.curve.map(|p| pt(p.x, p.y + s.staff_y[l.row]));
            out.items.push(Item { shape: Shape::Curve { p, thickness: 0.22 }, elem: None, mark: l.id.map(MarkId::Slur) });
        }
        for c in s.marks.crossings.iter() {
            let p = c.curve(|row| s.staff_y[row]);
            let (y0, y1) = p.iter().fold((f32::MAX, f32::MIN), |(a, b), p| (a.min(p.y), b.max(p.y)));
            if p[3].x >= clip.min.x && p[0].x <= clip.max.x && y1 >= clip.min.y && y0 <= clip.max.y {
                out.items.push(Item { shape: Shape::Curve { p, thickness: 0.22 }, elem: None, mark: Some(MarkId::Slur(c.id)) });
            }
        }
        for b in s.marks.brackets.iter().filter(|b| seen(0, b.x0, b.x1)) {
            let y = s.staff_y[0] + b.y;
            out.hline(b.x0, b.x1, y, THIN_BAR, None);
            if let Some(t) = &b.text {
                out.vline(b.x0 + THIN_BAR / 2.0, y, y + HOOK, THIN_BAR, None);
                out.text(Face::Roman, t, b.x0 + 0.6, y + 1.9, 2.0, 0.0);
            }
            if b.closed {
                out.vline(b.x1 - THIN_BAR / 2.0, y, y + HOOK, THIN_BAR, None);
            }
        }
        for m in s.marks.marks.iter().filter(|m| seen(m.row, m.x0, m.x1)) {
            let y = s.staff_y[m.row] + m.y;
            let first = out.items.len();
            match &m.sign {
                Sign::Dynamic(g) => out.music(*g, m.x0 - music_bounds(*g).min.x, y, 1.0, None),
                Sign::Words(face, text) => out.text(*face, text, m.x0, y, WORDS, 0.0),
                Sign::Chord(text) => out.text(Face::Roman, text, m.x0, y, CHORD, 0.0),
                Sign::Syllable(text, loc, _) => {
                    out.text(Face::Roman, text, m.x0, y, SUNG, 0.0);
                    out.items[first..].iter_mut().for_each(|i| i.elem = Some(Elem::new(*loc, None)));
                }
                Sign::Rule => out.line(pt(m.x0, y), pt(m.x1, y), STEM),
                Sign::Again(n, over) => {
                    out.music(again(*n), m.x0, y, 1.0, None);
                    if *n > 1 {
                        let g = digits(*n, TIME_ZERO).next().unwrap_or(' ');
                        out.music(g, (m.x0 + m.x1) / 2.0 - music_bounds(g).max.x / 2.0, y - over, 1.0, None);
                    }
                }
                Sign::Stop(a) => out.music(articulation(*a, true), m.x0, y, 1.0, None),
                Sign::Ornament(o) => ornament(o, m, y, out),
                Sign::Octave { octaves, again, ends } => {
                    let mut x = m.x0;
                    for g in octave(*octaves, *again) {
                        out.music(g, x, y, 1.0, None);
                        x += music_bounds(g).max.x + 0.1;
                    }
                    // Along the top of the numeral above the staff, and along its foot below it.
                    let (line, toward) = if *octaves > 0 { (y - octave_height(*octaves) + HAIRPIN / 2.0, 1.0) } else { (y, -1.0) };
                    x += 0.2;
                    if dashes(x, m.x1, line, out) && *ends {
                        out.line(pt(m.x1, line), pt(m.x1, line + 0.9 * toward), HAIRPIN);
                    }
                }
                Sign::Pedal(from, to) => {
                    let mut x = m.x0;
                    match from {
                        PedalStart::Sign => {
                            out.music(PED, x, y, PEDAL, None);
                            x += music_bounds(PED).max.x * PEDAL + 0.3;
                        }
                        // The far half of a notch.
                        PedalStart::Changed => {
                            out.line(pt(x, y - 1.0), pt(x + NOTCH, y), HAIRPIN);
                            x += NOTCH;
                        }
                        PedalStart::Again => {}
                    }
                    let end = if *to == PedalEnd::Changed { (m.x1 - NOTCH).max(x) } else { m.x1 };
                    out.line(pt(x, y), pt(end, y), HAIRPIN);
                    match to {
                        PedalEnd::Up => out.line(pt(end, y), pt(end, y - 1.0), HAIRPIN),
                        PedalEnd::Changed => out.line(pt(end, y), pt(m.x1, y - 1.0), HAIRPIN),
                        PedalEnd::On => {}
                    }
                }
                Sign::Gradual(text) => {
                    out.text(Face::Italic, text, m.x0, y, WORDS, 0.0);
                    dashes(m.x0 + text_width(Face::Italic, text, WORDS) + 0.7, m.x1, y - 0.45, out);
                }
                Sign::Hairpin(a, b) => {
                    // Level with the middle of the dynamics.
                    let mid = y - 0.45;
                    for up in [-1.0, 1.0] {
                        out.line(pt(m.x0, mid + a * up), pt(m.x1, mid + b * up), HAIRPIN);
                    }
                }
            }
            out.items[first..].iter_mut().for_each(|i| i.mark = m.id);
        }
    }

    /// Consecutive parts of one family, as ranges of rows.
    fn families(score: &Score, staves: &[StaffId]) -> Vec<(std::ops::Range<usize>, usize)> {
        let mut out: Vec<(std::ops::Range<usize>, usize, Family)> = Vec::new();
        let mut previous = None;
        for (row, id) in staves.iter().enumerate() {
            let family = score.parts[id.part].instrument.family;
            let new_part = usize::from(previous != Some(id.part));
            previous = Some(id.part);
            match out.last_mut() {
                Some((r, parts, f)) if *f == family => {
                    r.end = row + 1;
                    *parts += new_part;
                }
                _ => out.push((row..row + 1, 1, family)),
            }
        }
        out.into_iter().map(|(r, n, _)| (r, n)).collect()
    }

    /// The top and bottom of a barline over some rows: those that are there on either side of it, if
    /// any are.
    fn across((score, s, sides): Beside, mut rows: std::ops::Range<usize>) -> Option<(f32, f32)> {
        let there = |row: usize| sides.iter().any(|u| !s.units[*u].eng.staves[row].absent);
        while !rows.is_empty() && !there(rows.end - 1) {
            rows.end -= 1;
        }
        while !rows.is_empty() && !there(rows.start) {
            rows.start += 1;
        }
        let ends = |row: usize| barline(score.parts[s.staves[row].part].at(s.units[sides[0]].measure).lines);
        (!rows.is_empty()).then(|| (s.staff_y[rows.start] + ends(rows.start).0, s.staff_y[rows.end - 1] + ends(rows.end - 1).1))
    }

    fn left_edge(&self, score: &Score, index: usize, s: &System, out: &mut Scene) {
        let start = s.units[0].measure;
        let beside = (score, s, [0, 0]);
        let Some((first, last)) = Self::across(beside, 0..s.staff_y.len()) else { return };
        if s.staves.len() > 1 {
            out.vline(s.left, first, last, THIN_BAR, None);
        }
        for (rows, parts) in Self::families(score, &s.staves) {
            if parts > 1 {
                let Some((a, b)) = Self::across(beside, rows) else { continue };
                let (a, b) = (a - 0.3, b + 0.3);
                let x = s.left - 1.1;
                out.rect(x, a, x + THICK_BAR, b, None);
                out.music(BRACKET_TOP, x, a, 1.0, None);
                out.music(BRACKET_BOTTOM, x, b, 1.0, None);
            }
        }
        for &p in &self.view.parts {
            let rows: Vec<f32> =
                s.staves.iter().zip(&s.staff_y).filter(|(id, _)| id.part == p && score.is_there(**id, start)).map(|(_, y)| *y).collect();
            let (Some(a), Some(b)) = (rows.first(), rows.last()) else { continue };
            let (a, b) = (*a, b + 4.0);
            if rows.len() > 1 && score.parts[p].divides() {
                // One section, divided: outside the bracket of its family.
                let x = s.left - 1.75;
                out.vline(x, a, b, THIN_BAR, None);
                for y in [a + THIN_BAR / 2.0, b - THIN_BAR / 2.0] {
                    out.hline(x - THIN_BAR / 2.0, s.left - 1.1, y, THIN_BAR, None);
                }
            } else if rows.len() > 1 {
                let k = (b - a) / 3.99;
                let size = MUSIC * k.min(3.0);
                let shape = Shape::Glyph {
                    face: Face::Music,
                    ch: BRACE,
                    at: pt(s.left - 0.35 - 0.33 * k.min(3.0), b),
                    size,
                    stretch: k / k.min(3.0),
                };
                out.push(shape, None);
            }
            if self.view.parts.len() > 1 {
                let p = &score.parts[p];
                let name = if index == 0 { &p.instrument.name } else { &p.at(start).short };
                let off = if rows.len() > 1 && p.divides() { 2.5 } else { 2.2 };
                out.text(Face::Roman, name, s.left - off, (a + b) / 2.0 + 0.7, NAME_SIZE, 1.0);
            }
        }
    }

    /// Top and bottom of each stretch of a barline down the system.
    fn bars(beside: Beside) -> Vec<(f32, f32)> {
        let (score, s, _) = beside;
        let mut out = Vec::new();
        for (rows, _) in Self::families(score, &s.staves) {
            // Voices keep their own barlines, so that words are not struck through.
            let family = score.parts[s.staves[rows.start].part].instrument.family;
            if family == Family::Voice {
                out.extend(rows.filter_map(|r| Self::across(beside, r..r + 1)));
            } else {
                out.extend(Self::across(beside, rows));
            }
        }
        out
    }

    fn barline(&self, beside: Beside, x: f32, kind: Barline, out: &mut Scene) {
        for (a, b) in Self::bars(beside) {
            let half = THIN_BAR / 2.0;
            match kind {
                Barline::Single => out.vline(x - half, a, b, THIN_BAR, None),
                Barline::Double => {
                    out.vline(x - half, a, b, THIN_BAR, None);
                    out.vline(x - half - 0.55, a, b, THIN_BAR, None);
                }
                Barline::Final => {
                    out.rect(x - THICK_BAR, a, x, b, None);
                    out.vline(x - THICK_BAR - 0.45, a, b, THIN_BAR, None);
                }
            }
        }
    }

    /// A repeat sign with its outer edge at `x`, facing right (`1.0`) or left (`-1.0`). Where one
    /// ends as another starts, they share a thick line.
    fn repeat(&self, beside: Beside, x: f32, facing: f32, thick: bool, out: &mut Scene) {
        for (a, b) in Self::bars(beside) {
            if thick {
                out.rect(x.min(x + THICK_BAR * facing), a, x.max(x + THICK_BAR * facing), b, None);
            }
            let from = if thick { REPEAT_LINES } else { REPEAT_LINES - THICK_BAR };
            out.vline(x + (from - THIN_BAR / 2.0) * facing, a, b, THIN_BAR, None);
        }
        let dot = music_bounds(DOT);
        let lines = if thick { REPEAT_LINES } else { REPEAT_LINES - THICK_BAR };
        let centre = x + (lines + 0.55) * facing - (dot.min.x + dot.max.x) / 2.0;
        let (_, s, sides) = beside;
        let within = &s.units[sides[usize::from(facing > 0.0)]].eng;
        for (y, _) in s.staff_y.iter().zip(&within.staves).filter(|(_, e)| !e.absent) {
            for space in [1.5, 2.5] {
                out.music(DOT, centre, y + space, 1.0, None);
            }
        }
    }

    /// The measure's number, over the top staff.
    fn number(&self, score: &Score, index: usize, s: &System, u: usize, out: &mut Scene) {
        let m = s.units[u].measure;
        let continuous = matches!(self.flow, Flow::Continuous);
        if m > 0 && score.is_counted(m) && ((u == 0 && index > 0) || continuous) {
            let up = number_height(&s.units[u], u == 0);
            out.text(Face::Italic, &score.measure_number(m).to_string(), s.x[u], s.staff_y[0] - up, 1.9, 0.0);
        }
    }

    /// Signs, rehearsal and tempo marks, and instructions to jump.
    fn over(&self, s: &System, o: &Over, out: &mut Scene) {
        let (x, y) = (o.x, s.staff_y[0] + o.y);
        // Signs are as tall as they are deep, and stand on the line like letters.
        let sign = |c: char, x: f32, scale: f32, out: &mut Scene| {
            let b = music_bounds(c);
            out.music(c, x - b.min.x * scale, y + (0.3 - b.max.y) * scale, scale, None);
        };
        match &o.what {
            Above::Sign(c) => sign(*c, x, SIGN, out),
            Above::Rehearsal(r) => {
                let w = text_width(Face::Bold, r, 2.8) + 1.2;
                let (a, b) = (y - 2.5, y + 0.6);
                out.text(Face::Bold, r, x + w / 2.0, y - 0.1, 2.8, 0.5);
                out.hline(x, x + w, a, THIN_BAR, None);
                out.hline(x, x + w, b, THIN_BAR, None);
                out.vline(x, a, b, THIN_BAR, None);
                out.vline(x + w, a, b, THIN_BAR, None);
            }
            Above::Tempo(t, mark) if t.is_empty() => out.text(Face::Roman, mark, x, y, 2.3, 0.0),
            Above::Tempo(t, mark) => {
                out.text(Face::Bold, t, x, y, 2.6, 0.0);
                out.text(Face::Roman, mark, x + text_width(Face::Bold, t, 2.6) + 0.8, y, 2.1, 0.0);
            }
            Above::Gradual(t, width) => {
                out.text(Face::Italic, t, x, y, SPEED, 0.0);
                let from = if t.is_empty() { x } else { x + text_width(Face::Italic, t, SPEED) + 0.7 };
                let count = ((x + width - from + DASH) / (DASH * 2.0)).floor().max(0.0) as usize;
                for i in 0..count {
                    let a = from + i as f32 * DASH * 2.0;
                    out.line(pt(a, y - 0.5), pt(a + DASH, y - 0.5), HAIRPIN);
                }
            }
            Above::Jump(t, coda) => {
                out.text(Face::Italic, t, x, y, 2.4, 0.0);
                if *coda {
                    sign(CODA, x + text_width(Face::Italic, t, 2.4) + 0.4, SMALL_SIGN, out);
                }
            }
        }
    }

    /// A beam between staves, with the stems that go to it.
    fn knee(&self, s: &System, u: usize, k: &Knee, xs: &[f32], out: &mut Scene) {
        let eng = &s.units[u].eng;
        let x: Vec<f32> = k.all(eng).map(|(_, c)| s.x[u] + xs[c.col] + c.stem.as_ref().map_or(0.0, |s| s.dx)).collect();
        let (a, z) = (x[0], x[x.len() - 1]);
        let (y0, y1) = k.ends(eng, &x, |row| s.staff_y[row]);
        let at = |x: f32| y0 + (y1 - y0) * (x - a) / (z - a).max(0.01);
        let inward = if k.hangs() { 1.0 } else { -1.0 };
        runs(&k.runs, |i| x[i], at, inward, 1.0, out);
        for (i, (row, c)) in k.all(eng).enumerate() {
            let Some(st) = &c.stem else { continue };
            // To the farthest of its own beams.
            let through = (c.dur.base.flags().max(1) - 1) as f32 * BEAM_STEP + BEAM - 0.1;
            let end = at(x[i]) + if c.up == k.hangs() { 0.1 * inward } else { through * inward };
            let base = s.staff_y[row] + st.base;
            let whole = Some(Elem { loc: c.loc(s.units[u].measure), grace: None, pitch: c.heads.first().map(|h| h.pitch) });
            out.vline(x[i], base.min(end), base.max(end), STEM, whole);
        }
        if let Some(n) = k.number {
            let mid = (a + z) / 2.0;
            // On the side where there is no stem.
            let near = k.all(eng).zip(&x).min_by(|p, q| (p.1 - mid).abs().total_cmp(&(q.1 - mid).abs()));
            let over = near.is_some_and(|((_, c), _)| c.up);
            let thick = k.thickness();
            let (top, bottom) = if k.hangs() { (0.0, thick) } else { (-thick, 0.0) };
            let y = at(mid) + if over { top - 0.35 } else { bottom + 1.65 };
            number(n, mid, y, out);
        }
    }

    fn ties(&self, s: &System, u: usize, row: usize, xs: &[f32], out: &mut Scene) {
        let eng = &s.units[u].eng;
        let staff = &eng.staves[row];
        let y = s.staff_y[row];
        for (i, c) in staff.chords.iter().enumerate() {
            let middle = (c.heads.len() as f32 - 1.0) / 2.0;
            let shared = staff.chords.iter().any(|d| d.voice != c.voice);
            for (n, h) in c.heads.iter().enumerate().filter(|(_, h)| h.tie) {
                // The next event in this voice, here or over the barline.
                let to = next_of(s, u, i, c, row).and_then(|(row, d, x)| {
                    let (dx, pos) = head_at(d, h.pitch)?;
                    Some((x + dx, s.staff_y[row] + pos as f32 / 2.0))
                });
                // A new clef in between moves the second note, as another staff does.
                let (to, end) = to.unwrap_or((s.x[u + 1] - 0.3, y + h.pos as f32 / 2.0));
                // Start clear of any dots.
                let dots = c.dots.iter().map(|d| d.0 + 0.45).fold(0.0, f32::max);
                let from = s.x[u] + xs[c.col] + (h.dx + music_bounds(h.glyph).max.x).max(dots);
                // Chords split their ties up and down; single notes curve away from the stem. Voices that
                // share the staff keep to their side of it.
                let over = if shared { goes_up(c.voice) } else if c.heads.len() > 1 { (n as f32) < middle || (n as f32 == middle && !c.up) } else { !c.up };
                let elem = Some(Elem::new(c.loc(s.units[u].measure), Some(h.pitch)));
                arc((from + 0.05, to - 0.05), (y + h.pos as f32 / 2.0, end), over, elem, out);
            }
        }
        for c in &staff.chords {
            let at = |g: &Chord| s.x[u] + xs[g.col] + g.dx;
            for (i, g) in c.graces.iter().enumerate() {
                let side = |g: &Chord| g.grace.map(|id| id.after);
                let next = c.graces.get(i + 1).filter(|n| side(n) == side(g)).map(|n| (n, at(n))).or_else(|| (side(g) == Some(false)).then_some((c, s.x[u] + xs[c.col])));
                for h in g.heads.iter().filter(|h| h.tie) {
                    let Some((x, (dx, pos))) = next.and_then(|(n, x)| Some((x, head_at(n, h.pitch)?))) else { continue };
                    let dots = g.dots.iter().map(|d| d.0 + 0.3).fold(0.0, f32::max);
                    let from = at(g) + (h.dx + music_bounds(h.glyph).max.x * g.scale).max(dots);
                    let elem = Some(Elem { loc: g.loc(s.units[u].measure), grace: g.grace, pitch: Some(h.pitch) });
                    arc((from, x + dx - 0.05), (y + h.pos as f32 / 2.0, y + pos as f32 / 2.0), !g.up, elem, out);
                }
            }
        }
        if u == 0 {
            for (pos, over) in &staff.tied_in {
                let to = s.x[0] + eng.lead;
                let y = y + *pos as f32 / 2.0;
                arc((to - 2.0, to - 0.1), (y, y), *over, None, out);
            }
        }
    }

    /// Lines from notes to those they slide to, paired from the top of each chord.
    fn glisses(&self, score: &Score, s: &System, u: usize, row: usize, xs: &[f32], out: &mut Scene) {
        let unit = &s.units[u];
        let staff = &unit.eng.staves[row];
        let y = s.staff_y[row];
        let mut slide = |a: Pt, b: Pt| {
            // Short of both heads, and level with neither.
            let (w, h) = (b.x - a.x, b.y - a.y);
            let trim = 0.25 / w.hypot(h).max(0.5);
            out.line(pt(a.x + w * trim, a.y + h * trim), pt(b.x - w * trim, b.y - h * trim), 0.16);
        };
        let height = |h: &measure::Head| y + h.pos as f32 / 2.0;
        let start = |c: &Chord, h: &measure::Head| {
            let dots = c.dots.iter().map(|d| d.0 + 0.4).fold(0.0, f32::max);
            pt(s.x[u] + xs[c.col] + (h.dx + music_bounds(h.glyph).max.x).max(dots), height(h))
        };
        for (i, c) in staff.chords.iter().enumerate().filter(|(_, c)| c.gliss) {
            if let Some((to, d, x)) = next_of(s, u, i, c, row) {
                for (h, k) in c.heads.iter().zip(&d.heads) {
                    slide(start(c, h), pt(x - d.left, s.staff_y[to] + k.pos as f32 / 2.0));
                }
            } else if let Some((_, e)) = score.next_event(c.loc(unit.measure)) {
                // Over the end of the system: half way there.
                for (h, n) in c.heads.iter().zip(e.notes.iter().rev()) {
                    let a = start(c, h);
                    let by = (h.pitch.diatonic() - n.pitch.diatonic()) as f32 / 4.0;
                    slide(a, pt(s.x[u + 1] - 0.3, a.y + by));
                }
            }
        }
        for c in staff.chords.iter().filter(|c| u == 0 && c.at.is_zero()) {
            let Some((_, e)) = score.previous_event(c.loc(unit.measure)).filter(|p| p.1.gliss) else { continue };
            for (h, n) in c.heads.iter().zip(e.notes.iter().rev()) {
                let end = pt(s.x[0] + xs[c.col] - c.left, height(h));
                let by = (h.pitch.diatonic() - n.pitch.diatonic()) as f32 / 4.0;
                slide(pt(end.x - 1.1, end.y + by.clamp(-1.5, 1.5)), end);
            }
        }
    }
}

/// What comes after chord `i` of a row in its own voice, here or over the barline, with its row and
/// place.
fn next_of<'a>(s: &'a System, u: usize, i: usize, c: &Chord, row: usize) -> Option<(usize, &'a Chord, f32)> {
    let eng = &s.units[u].eng;
    let same = |d: &Chord| (d.staff, d.voice) == (c.staff, c.voice);
    let near = eng.staves[row].chords.get(i + 1).filter(|d| same(d) && d.index == c.index + 1).map(|d| (row, d));
    let here = near.or_else(|| eng.find(c.staff, c.voice, |d| d.index == c.index + 1));
    if let Some((row, d)) = here {
        return Some((row, d, s.x[u] + eng.xs(s.stretch)[d.col]));
    }
    let next = s.units.get(u + 1)?;
    let (row, d) = next.eng.find(c.staff, c.voice, |d| d.index == 0)?;
    Some((row, d, s.x[u + 1] + next.eng.xs(s.stretch)[d.col]))
}

/// The number of a tuplet, by its middle and foot.
fn number(n: u8, mid: f32, y: f32, out: &mut Scene) {
    let glyphs: Vec<char> = digits(n.into(), TUPLET_ZERO).collect();
    let w = glyphs.len() as f32 * 1.1;
    for (i, g) in glyphs.iter().enumerate() {
        out.music(*g, mid - w / 2.0 + i as f32 * 1.1, y, 0.9, None);
    }
}

/// An ornament on a baseline, with its accidentals and line.
fn ornament(o: &Ornate, m: &Mark, y: f32, out: &mut Scene) {
    let mut x = m.x0;
    if let Some(g) = o.glyph {
        let b = music_bounds(g);
        out.music(g, x, y, 1.0, None);
        for (sign, over) in [(o.above, true), (o.below, false)] {
            let Some(a) = sign else { continue };
            let s = music_bounds(a);
            let at = if over { y + b.min.y - 0.25 - s.max.y * SMALL } else { y + b.max.y + 0.25 - s.min.y * SMALL };
            out.music(a, x + (b.max.x - s.max.x * SMALL) / 2.0, at, SMALL, None);
        }
        x += b.max.x + 0.1;
    }
    if o.line {
        let waves = ((m.x1 - x) / WAVE_STEP).round().max(1.0) as usize;
        (0..waves).for_each(|i| out.music(WAVE, x + i as f32 * WAVE_STEP, y, 1.0, None));
    }
}

/// A wavy line down the side of a chord, thickest where it crosses its own middle.
fn arpeggio(a: &Spread, x: f32, y: f32, out: &mut Scene) {
    const STEP: usize = 6;
    let waves = ((a.bottom - a.top) / 0.95).round().max(2.0);
    let n = waves as usize * STEP;
    let edge = |i: usize| {
        let t = i as f32 / n as f32;
        let turn = t * waves * std::f32::consts::TAU;
        let half = 0.09 + 0.07 * turn.cos().abs();
        let (cx, cy) = (x + a.dx + turn.sin() * 0.22, y + a.top + (a.bottom - a.top) * t);
        (pt(cx - half, cy), pt(cx + half, cy))
    };
    for i in 0..n {
        let ((a, b), (c, d)) = (edge(i), edge(i + 1));
        out.push(Shape::Quad([a, b, d, c]), None);
    }
    if a.down {
        let (x, y) = (x + a.dx, y + a.bottom);
        out.push(Shape::Quad([pt(x - 0.35, y - 0.1), pt(x + 0.35, y - 0.1), pt(x, y + 0.65), pt(x, y + 0.65)]), None);
    }
}

fn head_at(c: &Chord, pitch: Pitch) -> Option<(f32, i32)> {
    c.heads.iter().find(|h| h.pitch == pitch).map(|h| (h.dx, h.pos))
}

fn arc((x0, x1): (f32, f32), (y0, y1): (f32, f32), over: bool, elem: Option<Elem>, out: &mut Scene) {
    let sign = if over { -1.0 } else { 1.0 };
    let w = (x1 - x0).max(0.8);
    let h = (0.35 + w * 0.08).min(1.1) * sign;
    let at = |t: f32, h: f32| pt(x0 + w * t, y0 + (y1 - y0) * t + 0.35 * sign + h);
    let p = [at(0.0, 0.0), at(0.25, h), at(0.75, h), at(1.0, 0.0)];
    out.push(Shape::Curve { p, thickness: 0.22 }, elem);
}

fn draw_staff(e: &StaffEng, unit: &Unit, (x0, x1): (f32, f32), y: f32, xs: &[f32], out: &mut Scene) {
    if e.absent {
        return;
    }
    let eng = &unit.eng;
    for f in &e.lead {
        out.music(f.glyph, x0 + f.x, y + f.y, f.scale, None);
    }
    for f in &e.tail {
        out.music(f.glyph, x1 - f.x, y + f.y, f.scale, None);
    }
    if eng.span > 1 {
        let (a, b) = (x0 + eng.lead, x1 - 1.3);
        out.rect(a, y + 1.5, b, y + 2.5, None);
        out.vline(a, y + 1.0, y + 3.0, THIN_BAR, None);
        out.vline(b, y + 1.0, y + 3.0, THIN_BAR, None);
        let glyphs: Vec<char> = digits(eng.span, TIME_ZERO).collect();
        let mut x = (a + b) / 2.0 - glyphs.len() as f32 * 0.94;
        for g in glyphs {
            out.music(g, x, y + barline(e.lines).0 - 1.6, 1.0, None);
            x += 1.88;
        }
        return;
    }
    for c in &e.clefs {
        out.music(c.glyph, x0 + xs[c.col] + c.dx, y + c.y, CLEF_CHANGE, None);
    }
    if !e.short_rests.is_empty() {
        const APART: f32 = 1.9;
        let mut x = (x0 + eng.lead - 1.0 + x1) / 2.0 - APART * (e.short_rests.len() as f32 - 1.0) / 2.0 - 0.56;
        for d in &e.short_rests {
            let (glyph, ry) = rest(d.base, e.lines);
            out.music(glyph, x, y + ry, 1.0, None);
            let dots = (0..d.dots).map(|i| x + music_bounds(glyph).max.x + 0.4 + 0.6 * f32::from(i));
            dots.for_each(|dx| out.music(DOT, dx, y + ry.floor() - 0.5, 1.0, None));
            x += APART;
        }
    } else if e.full_rest && !e.again {
        let x = (x0 + eng.lead - 1.0 + x1) / 2.0 - 0.56;
        let (glyph, ry) = rest(Base::Whole, e.lines);
        let ry = e.rest_y.unwrap_or(ry);
        out.music(glyph, x, y + ry, 1.0, None);
        let (first, last) = lines(e.lines);
        if !(first..=last).contains(&ry) {
            out.hline(x - 0.4, x + 1.5, y + ry, LEDGER, None);
        }
    }

    let beamed: std::collections::HashSet<usize> = e.beams.iter().flat_map(|b| b.chords.iter().copied()).collect();
    for (i, c) in e.chords.iter().enumerate() {
        for side in c.sides() {
            draw_chord(side, unit.measure, x0 + xs[side.col], y, beamed.contains(&i), out);
        }
        if let Some(o) = &c.other {
            strokes_between(c, o, (x0 + xs[c.col], x0 + xs[o.col]), y, out);
        }
        draw_graces(c, unit.measure, x0, y, xs, out);
    }
    for b in &e.beams {
        draw_beam(b, &e.chords, |c| x0 + xs[c.col], y, out);
    }

    for t in &e.tuplets {
        let (a, b) = (x0 + xs[t.cols.0], x0 + xs[t.cols.1] + HEAD);
        let (mid, ty) = ((a + b) / 2.0, y + t.y);
        let w = digits(t.number.into(), TUPLET_ZERO).count() as f32 * 1.1;
        number(t.number, mid, ty + 0.65, out);
        if t.bracket {
            let hook = if t.above { 0.8 } else { -0.8 };
            out.hline(a, mid - w / 2.0 - 0.4, ty, 0.14, None);
            out.hline(mid + w / 2.0 + 0.4, b, ty, 0.14, None);
            out.vline(a, ty.min(ty + hook), ty.max(ty + hook), 0.14, None);
            out.vline(b, ty.min(ty + hook), ty.max(ty + hook), 0.14, None);
        }
    }
}

/// `x` gives the place of a chord.
fn draw_beam(b: &Beam, chords: &[Chord], x: impl Fn(&Chord) -> f32, y: f32, out: &mut Scene) {
    let stem_x = |i: usize| {
        let c = &chords[b.chords[i]];
        x(c) + c.stem.as_ref().map_or(0.0, |s| s.dx)
    };
    let k = chords[b.chords[0]].scale;
    let (a, z) = (stem_x(0), stem_x(b.chords.len() - 1));
    let inward = if b.up { k } else { -k };
    let at = |x: f32| y + b.y.0 + (b.y.1 - b.y.0) * (x - a) / (z - a).max(0.01);
    runs(&b.runs, stem_x, at, inward, k, out);
}

/// All the stretches of a beam, given where its stems are and how high its outer edge is there.
fn runs(all: &[BeamRun], stem_x: impl Fn(usize) -> f32, at: impl Fn(f32) -> f32, inward: f32, k: f32, out: &mut Scene) {
    for (level, run, right) in all {
        let (half, stub) = (STEM / 2.0 * k, 1.1 * k);
        let (l, r) = if run.len() > 1 {
            (stem_x(run.start) - half, stem_x(run.end - 1) + half)
        } else if *right {
            (stem_x(run.start) - half, stem_x(run.start) + stub)
        } else {
            (stem_x(run.start) - stub, stem_x(run.start) + half)
        };
        let d = *level as f32 * BEAM_STEP * inward;
        let t = BEAM * inward;
        out.push(Shape::Quad([pt(l, at(l) + d), pt(r, at(r) + d), pt(r, at(r) + d + t), pt(l, at(l) + d + t)]), None);
    }
}

fn draw_graces(c: &Chord, measure: usize, x0: f32, y: f32, xs: &[f32], out: &mut Scene) {
    let place = |g: &Chord| x0 + xs[g.col] + g.dx;
    for (i, g) in c.graces.iter().enumerate() {
        let beamed = c.grace_beams.iter().any(|b| b.chords.contains(&i));
        draw_chord(g, measure, place(g), y, beamed, out);
        // A stroke rises through the first stem, across its flag or beam.
        let (Some(id), Some(s)) = (g.grace, &g.stem) else { continue };
        if id.index == 0 && c.slashed[usize::from(id.after)] {
            let (sx, tip) = (place(g) + s.dx, y + s.tip);
            let inward = if s.up { 1.0 } else { -1.0 };
            let (low, high) = if beamed { (1.0, -0.35) } else { (1.55, 0.35) };
            out.line(pt(sx - 0.6, tip + low * inward), pt(sx + 0.75, tip + high * inward), 0.11);
        }
    }
    for b in &c.grace_beams {
        draw_beam(b, &c.graces, place, y, out);
    }
}

fn draw_chord(c: &Chord, measure: usize, x: f32, y: f32, beamed: bool, out: &mut Scene) {
    let loc = c.loc(measure);
    let k = c.scale;
    let whole = Some(Elem { loc, grace: c.grace, pitch: c.heads.first().map(|h| h.pitch) });
    for (a, b, ly) in &c.ledgers {
        out.hline(x + a, x + b, y + ly, LEDGER, None);
    }
    if let Some((g, dx, ry)) = c.rest {
        out.music(g, x + dx, y + ry, k, Some(Elem::new(loc, None)));
    }
    for h in &c.heads {
        let elem = Some(Elem { loc, grace: c.grace, pitch: Some(h.pitch) });
        out.music(h.glyph, x + h.dx, y + h.pos as f32 / 2.0, k, elem);
    }
    for (g, dx, pos) in &c.accidentals {
        out.music(*g, x + dx, y + *pos as f32 / 2.0, k, None);
    }
    for (dx, dy) in &c.dots {
        out.music(DOT, x + dx, y + dy, k, None);
    }
    // A stem to another staff is drawn with its beam.
    if let Some(st) = c.stem.as_ref().filter(|_| !c.knee) {
        // Stop beamed stems just inside the beam.
        let inset = if !beamed { 0.0 } else if st.up { 0.1 } else { -0.1 };
        let (a, b) = (st.base.min(st.tip + inset), st.base.max(st.tip + inset));
        out.vline(x + st.dx, y + a, y + b, STEM * k, whole);
        if let Some(f) = c.flag {
            out.music(f, x + st.dx - STEM / 2.0 * k, y + st.tip, k, whole);
        }
    }
    for (g, dx, my) in &c.marks {
        out.music(*g, x + dx, y + my, k, None);
    }
    if let Some(a) = &c.arpeggio {
        arpeggio(a, x, y, out);
    }
    if let Some((dx, sy, _)) = c.strokes() {
        out.music(strokes(c.tremolo), x + dx, y + sy, 1.0, whole);
    }
}

/// The strokes of a two-note tremolo, like beams but standing clear of the stems, except as many
/// as the note value has flags.
fn strokes_between(c: &Chord, o: &Chord, (x0, x1): (f32, f32), y: f32, out: &mut Scene) {
    let n = c.tremolo as f32;
    let flags = c.dur.base.flags();
    let (a, b, inward) = match (&c.stem, &o.stem) {
        (Some(s), Some(t)) => (pt(x0 + s.dx, y + s.tip), pt(x1 + t.dx, y + t.tip), if s.up { 1.0 } else { -1.0 }),
        _ => {
            // Without stems the strokes float between the heads.
            let middle = |c: &Chord| {
                let (a, b) = (c.heads.first().map_or(4, |h| h.pos), c.heads.last().map_or(4, |h| h.pos));
                (a + b) as f32 / 4.0
            };
            let (p, q) = (middle(c), middle(o));
            let slope = ((q - p) * 0.5).clamp(-1.0, 1.0) / 2.0;
            let top = (p + q) / 2.0 - ((n - 1.0) * BEAM_STEP + BEAM) / 2.0;
            let start = c.heads.iter().map(|h| h.dx + music_bounds(h.glyph).max.x).fold(0.0, f32::max);
            (pt(x0 + start, y + top - slope), pt(x1 - o.left, y + top + slope), 1.0)
        }
    };
    let gap = ((b.x - a.x) * 0.2).clamp(0.3, 0.8);
    let at = |x: f32| a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x).max(0.01);
    for level in 0..c.tremolo as usize {
        let (l, r) = if level < flags { (a.x - STEM / 2.0, b.x + STEM / 2.0) } else { (a.x + gap, b.x - gap) };
        let d = level as f32 * BEAM_STEP * inward;
        let t = BEAM * inward;
        out.push(Shape::Quad([pt(l, at(l) + d), pt(r, at(r) + d), pt(r, at(r) + d + t), pt(l, at(l) + d + t)]), None);
    }
}

/// A note about to be written.
#[derive(Clone, Copy, Debug)]
pub struct Ghost {
    /// Left edge of the head.
    pub at: Pt,
    /// Half spaces below the top line.
    pub pos: i32,
    pub dur: Dur,
    pub is_rest: bool,
    /// An accidental to show.
    pub alter: Option<i8>,
    /// As grace notes are.
    pub small: bool,
    pub head: Head,
    /// Lines on the staff.
    pub lines: u8,
}

/// Draws a note or rest about to be written, with ledger lines, for previews.
pub fn ghost(g: Ghost) -> Scene {
    let Ghost { at, pos, dur, is_rest, alter, small, .. } = g;
    let mut out = Scene::default();
    let top = at.y - pos as f32 / 2.0;
    if is_rest {
        let (g, y) = rest(dur.base, g.lines);
        out.music(g, at.x, top + y, 1.0, None);
        return out;
    }
    let glyph = head(g.head, dur.base);
    let width = music_bounds(glyph).max.x;
    out.music(glyph, at.x, at.y, 1.0, None);
    if dur.base.has_stem() {
        let up = small || pos > 4 || g.lines == 1;
        let start = at.y + stem_start(glyph, up);
        let (x, y) = if up { (at.x + width - STEM / 2.0, at.y - 3.5) } else { (at.x + STEM / 2.0, at.y + 3.5) };
        out.vline(x, y.min(start), y.max(start), STEM, None);
        if let Some(f) = flag(dur.base, up) {
            out.music(f, x - STEM / 2.0, y, 1.0, None);
        }
    }
    if dur.dots > 0 {
        let y = if pos % 2 == 0 { at.y - 0.5 } else { at.y };
        out.music(DOT, at.x + width + 0.35, y, 1.0, None);
    }
    if let Some(a) = alter {
        let g = accidental(a);
        out.music(g, at.x - music_bounds(g).max.x - 0.2, at.y, 1.0, None);
    }
    let k = if small { GRACE } else { 1.0 };
    out.shrink(at, k);
    let (first, last) = lines(g.lines);
    for p in (pos..=first as i32 * 2 - 2).chain(last as i32 * 2 + 2..=pos).filter(|p| p % 2 == 0) {
        let over = LEDGER_OVERHANG * k;
        out.hline(at.x - over, at.x + width * k + over, top + p as f32 / 2.0, LEDGER, None);
    }
    out
}

/// Whole dashes, the last of them at the end. Returns whether there is room for any.
fn dashes(from: f32, to: f32, y: f32, out: &mut Scene) -> bool {
    let count = ((to - from + DASH) / (DASH * 2.0)).floor().max(0.0);
    let step = if count > 1.0 { (to - from - DASH) / (count - 1.0) } else { 0.0 };
    for i in 0..count as usize {
        let a = if count > 1.0 { from + i as f32 * step } else { to - DASH };
        out.line(pt(a, y), pt(a + DASH, y), HAIRPIN);
    }
    count > 0.0
}
