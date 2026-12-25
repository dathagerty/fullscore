//! Emits shapes for the visible part of a layout.

use crate::font::{Face, music_bounds, text_width};
use crate::layout::{Flow, Layout, NAME_SIZE, System, Unit};
use crate::measure::{Chord, StaffEng};
use crate::scene::{Elem, MUSIC, Pt, Rect, Scene, Shape, pt};
use crate::smufl::*;
use score::*;

impl Layout {
    /// Draws everything that may touch `clip`.
    pub fn draw(&self, score: &Score, clip: Rect) -> Scene {
        let mut out = Scene::default();
        for (i, s) in self.systems.iter().enumerate() {
            if s.bottom + 4.0 >= clip.min.y && s.top - 4.0 <= clip.max.y {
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
            out.text(Face::Roman, &p.instrument.name, top, top + 8.4, 2.6, 0.0);
        }
    }

    fn system(&self, score: &Score, index: usize, s: &System, clip: Rect, out: &mut Scene) {
        let right = s.x[s.x.len() - 1];
        let (x0, x1) = (s.left.max(clip.min.x), right.min(clip.max.x));
        for &y in &s.staff_y {
            if y + 4.0 >= clip.min.y && y <= clip.max.y {
                for i in 0..5 {
                    out.hline(x0, x1.max(x0), y + i as f32, STAFF_LINE, None);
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
            self.above(score, index, s, u, out);
            for (row, staff) in unit.eng.staves.iter().enumerate() {
                let y = s.staff_y[row];
                if y + staff.bottom >= clip.min.y - 2.0 && y + staff.top <= clip.max.y + 2.0 {
                    draw_staff(staff, unit, (s.x[u], s.x[u + 1]), y, &xs, out);
                    self.ties(s, u, row, &xs, out);
                }
            }
            let info = &score.measures[unit.measure + unit.eng.span - 1];
            self.barline(score, s, s.x[u + 1], info.barline, out);
        }
        self.slurs(s, first, last, out);
    }

    /// Consecutive visible parts of one family, as ranges of rows.
    fn families(&self, score: &Score) -> Vec<(std::ops::Range<usize>, usize)> {
        let mut out: Vec<(std::ops::Range<usize>, usize, Family)> = Vec::new();
        let mut previous = None;
        for (row, id) in self.staves.iter().enumerate() {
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

    fn left_edge(&self, score: &Score, index: usize, s: &System, out: &mut Scene) {
        let (first, last) = (s.staff_y[0], s.staff_y[s.staff_y.len() - 1] + 4.0);
        if self.staves.len() > 1 {
            out.vline(s.left, first, last, THIN_BAR, None);
        }
        for (rows, parts) in self.families(score) {
            if parts > 1 {
                let (a, b) = (s.staff_y[rows.start] - 0.3, s.staff_y[rows.end - 1] + 4.3);
                let x = s.left - 1.1;
                out.rect(x, a, x + THICK_BAR, b, None);
                out.music(BRACKET_TOP, x, a, 1.0, None);
                out.music(BRACKET_BOTTOM, x, b, 1.0, None);
            }
        }
        for &p in &self.view.parts {
            let rows: Vec<f32> =
                self.staves.iter().zip(&s.staff_y).filter(|(id, _)| id.part == p).map(|(_, y)| *y).collect();
            let (Some(a), Some(b)) = (rows.first(), rows.last()) else { continue };
            let b = b + 4.0;
            if rows.len() > 1 {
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
                let i = &score.parts[p].instrument;
                let name = if index == 0 { &i.name } else { &i.short };
                out.text(Face::Roman, name, s.left - 2.2, (a + b) / 2.0 + 0.7, NAME_SIZE, 1.0);
            }
        }
    }

    fn barline(&self, score: &Score, s: &System, x: f32, kind: Barline, out: &mut Scene) {
        for (rows, _) in self.families(score) {
            // Voices keep their own barlines, so that words are not struck through.
            let family = score.parts[self.staves[rows.start].part].instrument.family;
            let spans: Vec<(f32, f32)> = if family == Family::Voice {
                rows.map(|r| (s.staff_y[r], s.staff_y[r] + 4.0)).collect()
            } else {
                vec![(s.staff_y[rows.start], s.staff_y[rows.end - 1] + 4.0)]
            };
            for (a, b) in spans {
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
    }

    /// Measure numbers, tempo and rehearsal marks, over the top staff.
    fn above(&self, score: &Score, index: usize, s: &System, u: usize, out: &mut Scene) {
        let m = s.units[u].measure;
        let info = &score.measures[m];
        let x = s.x[u];
        let y = s.staff_y[0] + s.units.iter().map(|u| u.eng.staves[0].top).fold(-1.0, f32::min).min(-2.0) - 0.8;
        let mut tx = x + if u == 0 { 4.0 } else { 0.3 };
        let continuous = matches!(self.flow, Flow::Continuous);
        if m > 0 && ((u == 0 && index > 0) || continuous) {
            out.text(Face::Italic, &(m + 1).to_string(), x, s.staff_y[0] - if u == 0 { 2.6 } else { 0.8 }, 1.9, 0.0);
        }
        if let Some(r) = &info.rehearsal {
            let w = text_width(Face::Bold, r, 2.8) + 1.2;
            let (a, b) = (y - 2.5, y + 0.6);
            out.text(Face::Bold, r, x + w / 2.0, y - 0.1, 2.8, 0.5);
            for (x0, y0, x1, y1) in [(0.0, a, w, a), (0.0, b, w, b)] {
                out.hline(x + x0, x + x1, (y0 + y1) / 2.0, THIN_BAR, None);
            }
            out.vline(x, a, b, THIN_BAR, None);
            out.vline(x + w, a, b, THIN_BAR, None);
            tx = tx.max(x + w + 1.0);
        }
        if let Some(t) = &info.tempo {
            let mark = format!("♩ = {}", t.quarters.round());
            if t.text.is_empty() {
                out.text(Face::Roman, &mark, tx, y, 2.3, 0.0);
            } else {
                out.text(Face::Bold, &t.text, tx, y, 2.6, 0.0);
                let w = text_width(Face::Bold, &t.text, 2.6);
                out.text(Face::Roman, &format!("({mark})"), tx + w + 0.8, y, 2.1, 0.0);
            }
        }
    }

    fn ties(&self, s: &System, u: usize, row: usize, xs: &[f32], out: &mut Scene) {
        let eng = &s.units[u].eng;
        let staff = &eng.staves[row];
        let y = s.staff_y[row];
        for (i, c) in staff.chords.iter().enumerate() {
            let middle = (c.heads.len() as f32 - 1.0) / 2.0;
            for (n, h) in c.heads.iter().enumerate().filter(|(_, h)| h.tie) {
                // The next event in this voice, here or over the barline.
                let here = staff.chords.get(i + 1).filter(|d| d.voice == c.voice);
                let to = match here {
                    Some(d) => head_x(d, h.pitch).map(|dx| s.x[u] + xs[d.col] + dx),
                    None => s.units.get(u + 1).and_then(|next| {
                        let d = next.eng.staves[row].chords.iter().find(|d| d.voice == c.voice)?;
                        Some(s.x[u + 1] + next.eng.xs(s.stretch)[d.col] + head_x(d, h.pitch)?)
                    }),
                };
                let to = to.unwrap_or(s.x[u + 1] - 0.3);
                // Start clear of any dots.
                let dots = c.dots.iter().map(|d| d.0 + 0.45).fold(0.0, f32::max);
                let from = s.x[u] + xs[c.col] + (h.dx + music_bounds(h.glyph).max.x).max(dots);
                // Chords split their ties up and down; single notes curve away from the stem.
                let over = if c.heads.len() > 1 { (n as f32) < middle || (n as f32 == middle && !c.up) } else { !c.up };
                let elem = Some(Elem { loc: c.loc(s.units[u].measure), pitch: Some(h.pitch) });
                arc(from + 0.05, to - 0.05, y + h.pos as f32 / 2.0, over, elem, out);
            }
        }
        if u == 0 {
            for (pos, over) in &staff.tied_in {
                let to = s.x[0] + eng.lead;
                arc(to - 2.0, to - 0.1, y + *pos as f32 / 2.0, *over || *pos <= 4, None, out);
            }
        }
    }

    fn slurs(&self, s: &System, first: usize, last: usize, out: &mut Scene) {
        for (row, y) in s.staff_y.iter().enumerate() {
            for voice in 0..VOICES {
                let mut open: Option<(usize, usize)> = None;
                let mut continued = true;
                for u in 0..s.units.len() {
                    for (i, c) in s.units[u].eng.staves[row].chords.iter().enumerate() {
                        if c.voice != voice {
                            continue;
                        }
                        if c.slur_end {
                            // An end with no start on this system came from the one before.
                            if open.is_some() || continued {
                                self.slur(s, row, *y, voice, open, Some((u, i)), (first, last), out);
                            }
                            open = None;
                            continued = false;
                        }
                        if c.slur_start {
                            open = Some((u, i));
                            continued = false;
                        }
                    }
                }
                if open.is_some() {
                    self.slur(s, row, *y, voice, open, None, (first, last), out);
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn slur(
        &self,
        s: &System,
        row: usize,
        y: f32,
        voice: usize,
        from: Option<(usize, usize)>,
        to: Option<(usize, usize)>,
        visible: (usize, usize),
        out: &mut Scene,
    ) {
        let (a, b) = (from.unwrap_or((0, 0)), to.unwrap_or((s.units.len() - 1, usize::MAX)));
        if b.0 < visible.0 || a.0 > visible.1 {
            return;
        }
        let mut under: Vec<(f32, &Chord)> = Vec::new();
        for u in a.0..=b.0 {
            let eng = &s.units[u].eng;
            let xs = eng.xs(s.stretch);
            for (i, c) in eng.staves[row].chords.iter().enumerate() {
                let inside = (u, i) >= a && (u, i) <= b && c.voice == voice && !c.heads.is_empty();
                if inside {
                    under.push((s.x[u] + xs[c.col] + HEAD / 2.0, c));
                }
            }
        }
        let (Some(f), Some(l)) = (under.first(), under.last()) else { return };
        let both = s.units[a.0].eng.staves[row].chords.iter().any(|c| c.voice != voice);
        let over = if both { voice == 0 } else { under.iter().any(|(_, c)| !c.up) };
        let edge = |c: &Chord| if over { y + c.top() - 0.4 } else { y + c.bottom() + 0.4 };
        let start = if from.is_some() { pt(f.0, edge(f.1)) } else { pt(s.x[0] + s.units[0].eng.lead - 1.5, edge(f.1)) };
        let end = if to.is_some() { pt(l.0, edge(l.1)) } else { pt(s.x[s.x.len() - 1] - 0.4, edge(l.1)) };
        let sign = if over { -1.0 } else { 1.0 };
        let w = end.x - start.x;
        let mut h = (0.8 + w * 0.09).min(4.0);
        let curve = |h: f32| {
            [start, pt(start.x + w * 0.25, start.y + sign * h), pt(end.x - w * 0.25, end.y + sign * h), end]
        };
        // Raise the arch until it clears every note beneath it.
        while h < 12.0 {
            let p = curve(h);
            let hits = under.iter().any(|(x, c)| {
                let t = ((x - start.x) / w.max(0.1)).clamp(0.0, 1.0);
                t > 0.02 && t < 0.98 && (bezier(&p, t).y - edge(c)) * sign < 0.0
            });
            if !hits {
                break;
            }
            h += 0.4;
        }
        out.push(Shape::Curve { p: curve(h), thickness: 0.22 }, None);
    }
}

/// A point on a cubic curve.
pub fn bezier(p: &[Pt; 4], t: f32) -> Pt {
    let u = 1.0 - t;
    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
    pt(
        p.iter().zip(k).map(|(p, k)| p.x * k).sum(),
        p.iter().zip(k).map(|(p, k)| p.y * k).sum(),
    )
}

fn head_x(c: &Chord, pitch: Pitch) -> Option<f32> {
    c.heads.iter().find(|h| h.pitch == pitch).map(|h| h.dx)
}

fn arc(x0: f32, x1: f32, y: f32, over: bool, elem: Option<Elem>, out: &mut Scene) {
    let sign = if over { -1.0 } else { 1.0 };
    let w = (x1 - x0).max(0.8);
    let h = (0.35 + w * 0.08).min(1.1) * sign;
    let y = y + 0.35 * sign;
    let p = [pt(x0, y), pt(x0 + w * 0.25, y + h), pt(x0 + w * 0.75, y + h), pt(x0 + w, y)];
    out.push(Shape::Curve { p, thickness: 0.22 }, elem);
}

fn draw_staff(e: &StaffEng, unit: &Unit, (x0, x1): (f32, f32), y: f32, xs: &[f32], out: &mut Scene) {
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
            out.music(g, x, y - 1.6, 1.0, None);
            x += 1.88;
        }
        return;
    }
    if e.full_rest {
        let x = (x0 + eng.lead - 1.0 + x1) / 2.0 - 0.56;
        out.music(WHOLE_REST, x, y + 1.0, 1.0, None);
    }

    let beamed: std::collections::HashSet<usize> = e.beams.iter().flat_map(|b| b.chords.iter().copied()).collect();
    for (i, c) in e.chords.iter().enumerate() {
        let x = x0 + xs[c.col];
        let loc = c.loc(unit.measure);
        let whole = Some(Elem { loc, pitch: c.heads.first().map(|h| h.pitch) });
        for (a, b, ly) in &c.ledgers {
            out.hline(x + a, x + b, y + ly, LEDGER, None);
        }
        if let Some((g, ry)) = c.rest {
            out.music(g, x, y + ry, 1.0, Some(Elem { loc, pitch: None }));
            // Whole and half rests moved off the staff need a line of their own.
            if matches!(c.dur.base, Base::Whole | Base::Half) && !(0.0..=4.0).contains(&ry) {
                out.hline(x - 0.4, x + 1.5, y + ry, LEDGER, None);
            }
        }
        for h in &c.heads {
            let elem = Some(Elem { loc, pitch: Some(h.pitch) });
            out.music(h.glyph, x + h.dx, y + h.pos as f32 / 2.0, 1.0, elem);
        }
        for (g, dx, pos) in &c.accidentals {
            out.music(*g, x + dx, y + *pos as f32 / 2.0, 1.0, None);
        }
        for (dx, dy) in &c.dots {
            out.music(DOT, x + dx, y + dy, 1.0, None);
        }
        if let Some(st) = &c.stem {
            // Stop beamed stems just inside the beam.
            let inset = if !beamed.contains(&i) { 0.0 } else if st.up { 0.1 } else { -0.1 };
            let (a, b) = (st.base.min(st.tip + inset), st.base.max(st.tip + inset));
            out.vline(x + st.dx, y + a, y + b, STEM, whole);
            if let Some(f) = c.flag {
                out.music(f, x + st.dx - STEM / 2.0, y + st.tip, 1.0, whole);
            }
        }
        for (g, dx, my) in &c.marks {
            out.music(*g, x + dx, y + my, 1.0, None);
        }
        if let Some((g, dy)) = c.dynamic {
            let b = music_bounds(g);
            out.music(g, x + HEAD / 2.0 - (b.min.x + b.max.x) / 2.0, y + dy, 1.0, None);
        }
    }

    for b in &e.beams {
        let stem_x = |i: usize| {
            let c = &e.chords[b.chords[i]];
            x0 + xs[c.col] + c.stem.as_ref().map_or(0.0, |s| s.dx)
        };
        let (a, z) = (stem_x(0), stem_x(b.chords.len() - 1));
        let inward = if b.up { 1.0 } else { -1.0 };
        let at = |x: f32| y + b.y.0 + (b.y.1 - b.y.0) * (x - a) / (z - a).max(0.01);
        for (level, run, right) in &b.runs {
            let half = STEM / 2.0;
            let (l, r) = if run.len() > 1 {
                (stem_x(run.start) - half, stem_x(run.end - 1) + half)
            } else if *right {
                (stem_x(run.start) - half, stem_x(run.start) + 1.1)
            } else {
                (stem_x(run.start) - 1.1, stem_x(run.start) + half)
            };
            let d = *level as f32 * BEAM_STEP * inward;
            let t = BEAM * inward;
            out.push(Shape::Quad([pt(l, at(l) + d), pt(r, at(r) + d), pt(r, at(r) + d + t), pt(l, at(l) + d + t)]), None);
        }
    }

    for t in &e.tuplets {
        let (Some(f), Some(l)) = (e.chords.get(t.chords.start), e.chords.get(t.chords.end - 1)) else { continue };
        let (a, b) = (x0 + xs[f.col], x0 + xs[l.col] + HEAD);
        let (mid, ty) = ((a + b) / 2.0, y + t.y);
        let glyphs: Vec<char> = digits(t.number.into(), TUPLET_ZERO).collect();
        let w = glyphs.len() as f32 * 1.1;
        for (i, g) in glyphs.iter().enumerate() {
            out.music(*g, mid - w / 2.0 + i as f32 * 1.1, ty + 0.65, 0.9, None);
        }
        if t.bracket {
            let hook = if t.above { 0.8 } else { -0.8 };
            out.hline(a, mid - w / 2.0 - 0.4, ty, 0.14, None);
            out.hline(mid + w / 2.0 + 0.4, b, ty, 0.14, None);
            out.vline(a, ty.min(ty + hook), ty.max(ty + hook), 0.14, None);
            out.vline(b, ty.min(ty + hook), ty.max(ty + hook), 0.14, None);
        }
    }
}

/// A note or rest about to be written, with ledger lines, for previews. `at` is the left edge of
/// the head and `pos` its half spaces below the top line.
pub fn ghost(at: Pt, pos: i32, dur: Dur, is_rest: bool, alter: Option<i8>) -> Scene {
    let mut out = Scene::default();
    let top = at.y - pos as f32 / 2.0;
    if is_rest {
        let (g, y) = rest(dur.base);
        out.music(g, at.x, top + y, 1.0, None);
        return out;
    }
    let glyph = head(dur.base);
    let width = music_bounds(glyph).max.x;
    for p in (pos..=-2).chain(10..=pos).filter(|p| p % 2 == 0) {
        out.hline(at.x - LEDGER_OVERHANG, at.x + width + LEDGER_OVERHANG, top + p as f32 / 2.0, LEDGER, None);
    }
    out.music(glyph, at.x, at.y, 1.0, None);
    if dur.base.has_stem() {
        let up = pos > 4;
        let (x, y) = if up { (at.x + width - STEM / 2.0, at.y - 3.5) } else { (at.x + STEM / 2.0, at.y + 3.5) };
        out.vline(x, y.min(at.y), y.max(at.y), STEM, None);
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
    out
}
