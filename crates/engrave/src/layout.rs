//! Flows measures into systems and pages, and answers questions about places.

use crate::font::{Face, text_width};
use crate::marks::{bezier, Line, Marks, Pin, Sign, Spans};
use crate::measure::{Chord, Fixed, MeasureEng, engrave, engrave_rests, warning};
use crate::scene::{Elem, Pt, Rect, pt};
use crate::smufl::{HEAD, barline};
use score::*;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

pub const NAME_SIZE: f32 = 2.2;
pub const TITLE_HEIGHT: f32 = 11.0;
const PAGE_GAP: f32 = 6.0;

/// What to show: the whole score, or the parts of one or more players.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct View {
    /// Part indices, in display order.
    pub parts: Vec<usize>,
    /// Show every instrument at sounding pitch instead of as the player reads it.
    pub concert: bool,
}

impl View {
    pub fn full(score: &Score, concert: bool) -> Self {
        View { parts: (0..score.parts.len()).collect(), concert }
    }
    /// The part, if only one is shown.
    pub fn part(&self) -> Option<usize> {
        if let [part] = self.parts[..] { Some(part) } else { None }
    }
    pub fn staves(&self, score: &Score) -> Vec<StaffId> {
        let staves = |part: usize| (0..score.parts[part].staves.len()).map(move |staff| StaffId { part, staff });
        // Those for when a part is divided are left out if it never is.
        let used = |id: &StaffId| !score.is_extra(*id) || (0..score.measures.len()).any(|m| score.is_there(*id, m));
        self.parts.iter().copied().filter(|p| *p < score.parts.len()).flat_map(staves).filter(used).collect()
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Flow {
    /// One endless system, for editing a full score.
    Continuous,
    /// Systems broken to a width and stacked without end, for one part on a small screen.
    Wrapped { width: f32 },
    /// Pages, for print. Silent stretches of a single part become multi-measure rests.
    Pages { width: f32, height: f32, margin: f32 },
}

pub struct Unit {
    pub measure: usize,
    pub eng: Rc<MeasureEng>,
}

pub struct System {
    /// Those shown, from the top: not always all.
    pub staves: Vec<StaffId>,
    pub units: Vec<Unit>,
    /// Barline places: one per unit and one at the end. Absolute.
    pub x: Vec<f32>,
    pub stretch: f32,
    /// Left end of the staff lines.
    pub left: f32,
    /// Right end of the staff lines: past the last barline if there is a warning.
    pub right: f32,
    /// On each staff, signs after the last barline that warn of a new key or time.
    pub warning: Vec<Vec<Fixed>>,
    /// Top line of each staff. Absolute.
    pub staff_y: Vec<f32>,
    pub top: f32,
    pub bottom: f32,
    pub marks: Marks,
    /// On pages, a new line or page that was asked for after this one.
    pub turn: Option<Turn>,
}

impl System {
    pub fn measures(&self) -> Range<usize> {
        let first = self.units.first().map_or(0, |u| u.measure);
        first..self.units.last().map_or(0, |u| u.measure + u.eng.span)
    }
    /// The unit holding an absolute `x`, clamped to the ends.
    pub fn unit_at(&self, x: f32) -> usize {
        self.x.partition_point(|b| *b <= x).saturating_sub(1).min(self.units.len() - 1)
    }
}

pub struct Layout {
    pub(crate) staves: Vec<StaffId>,
    pub(crate) view: View,
    pub(crate) flow: Flow,
    /// The staves that pairs of players share where they can, in a condensed score.
    shared: Vec<Shared>,
    pub(crate) systems: Vec<System>,
    pages: usize,
    size: Pt,
}

type Key = (u64, u64, u64, bool);

/// Lays out documents, remembering engraved measures between calls.
#[derive(Default)]
pub struct Engraver {
    /// What was shown last, and whether with reminders.
    view: Option<(View, bool)>,
    cache: HashMap<Key, Rc<MeasureEng>>,
    engraved: usize,
}

struct Pass<'a> {
    score: &'a Score,
    revs: &'a [u64],
    staves: &'a [StaffId],
    concert: bool,
    old: HashMap<Key, Rc<MeasureEng>>,
    new: HashMap<Key, Rc<MeasureEng>>,
    engraved: usize,
}

impl Pass<'_> {
    fn measure(&mut self, m: usize, header: bool) -> Rc<MeasureEng> {
        // Ties, key changes and clef changes reach one measure either way.
        let rev = |i: Option<usize>| i.and_then(|i| self.revs.get(i)).copied().unwrap_or(0);
        let key = (rev(m.checked_sub(1)), rev(Some(m)), rev(Some(m + 1)), header);
        if let Some(e) = self.new.get(&key) {
            return e.clone();
        }
        let e = self.old.remove(&key).unwrap_or_else(|| {
            self.engraved += 1;
            Rc::new(engrave(self.score, self.staves, self.concert, m, header))
        });
        self.new.insert(key, e.clone());
        e
    }
    fn unit(&mut self, ms: &Range<usize>, header: bool) -> Unit {
        let eng = if ms.len() > 1 {
            Rc::new(engrave_rests(self.score, self.staves, self.concert, ms.clone(), header))
        } else {
            self.measure(ms.start, header)
        };
        Unit { measure: ms.start, eng }
    }
}

/// Runs of measures to show as one: singles, or silent stretches when condensing.
fn condense(score: &Score, staves: &[StaffId], condense: bool) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    let silent = |m: usize| {
        staves.iter().map(|s| score.staff_measure(*s, m)).all(|m| m.is_silent() && m.directions.is_empty() && m.fermata.is_none() && m.repeats.is_none()) && staves.iter().all(|s| score.cue_in(*s, m).is_none())
    };
    for m in 0..score.measures.len() {
        let alike = |m: usize| staves.iter().all(|s| score.is_there(*s, m) == score.is_there(*s, m - 1));
        let joins = condense && m > 0 && silent(m) && silent(m - 1) && alike(m) && {
            let (a, b) = (&score.measures[m - 1], &score.measures[m]);
            a.time == b.time
                && a.key == b.key
                && a.len() == b.len()
                && b.tempo.is_none()
                && score.turn(Some(staves[0].part), m - 1).is_none()
                && a.tempos.is_empty()
                && b.tempos.is_empty()
                && b.rehearsal.is_none()
                && a.barline == Barline::Single
                && a.fermata.is_none()
                && !(a.repeat_end.is_some() || a.to_coda || a.fine || a.jump.is_some())
                && !(b.repeat_start || b.segno || b.coda)
                && a.ending == b.ending
                && staves.iter().all(|s| score.staff_measure(*s, m).clef.is_none() && score.staff_measure(*s, m - 1).clefs.is_empty())
                && staves.iter().all(|s| score.parts[s.part].change_at(m).is_none())
        };
        match out.last_mut() {
            Some(r) if joins => r.end = m + 1,
            _ => out.push(m..m + 1),
        }
    }
    out
}

impl Engraver {
    /// Measures engraved since creation, for observing how incremental layout is.
    pub fn engraved(&self) -> usize {
        self.engraved
    }

    pub fn layout(&mut self, doc: &Document, view: &View, flow: Flow) -> Layout {
        self.lay_out(doc, view, flow, vec![])
    }

    /// The condensed score: pages on which pairs of players share a staff in every system where they
    /// can. Also returns the score it is a layout of, which is made for it.
    pub fn condensed(&mut self, score: &Score, concert: bool, flow: Flow) -> (Document, Layout) {
        let (mut apart, mut starts) = (vec![], vec![]);
        loop {
            let c = score.condensed(&apart, &starts);
            let doc = Document::new(c.score);
            let layout = self.lay_out(&doc, &View::full(doc.score(), concert), flow, c.shared);
            // Where two can't share a measure, they don't share the system. That can move its ends, so
            // it is done until all agree, which they do at last when nobody shares.
            let mut mixed = false;
            apart = layout.shared.iter().map(|s| s.apart.clone()).collect();
            for a in &mut apart {
                for ms in layout.systems.iter().map(System::measures) {
                    let here = &mut a[ms];
                    if here.contains(&true) && here.contains(&false) {
                        here.fill(true);
                        mixed = true;
                    }
                }
            }
            let now: Vec<usize> = layout.systems.iter().map(|s| s.measures().start).collect();
            if !mixed && now == starts {
                return (doc, layout);
            }
            starts = now;
        }
    }

    fn lay_out(&mut self, doc: &Document, view: &View, flow: Flow, shared: Vec<Shared>) -> Layout {
        let score = doc.score();
        let staves = view.staves(score);
        let now = (view.clone(), score.style.remind);
        if self.view.as_ref() != Some(&now) {
            self.cache.clear();
            self.view = Some(now);
        }
        let mut pass = Pass {
            score,
            revs: doc.revs(),
            staves: &staves,
            concert: view.concert,
            old: std::mem::take(&mut self.cache),
            new: HashMap::new(),
            engraved: 0,
        };

        let mut layout = Layout {
            staves: staves.clone(),
            view: view.clone(),
            flow,
            shared,
            systems: vec![],
            pages: 1,
            size: pt(0.0, 0.0),
        };
        if !staves.is_empty() {
            match flow {
                Flow::Continuous => layout.continuous(&mut pass),
                Flow::Wrapped { width } => layout.wrapped(&mut pass, width, f32::INFINITY, 2.0),
                Flow::Pages { width, height, margin } => layout.wrapped(&mut pass, width, height, margin),
            }
        }
        self.engraved += pass.engraved;
        self.cache = pass.new;
        layout
    }
}

/// What must come after the last measure of a unit.
fn turn_after(score: &Score, part: Option<usize>, u: &Unit) -> Option<Turn> {
    score.turn(part, u.measure + u.eng.span - 1)
}

/// The rows with anything to play or read in these measures. An instrument on more than one staff
/// shows all or none.
fn busy(score: &Score, staves: &[StaffId], ms: &Range<usize>, pins: &[Pin]) -> Vec<usize> {
    let plays = |id: &StaffId| {
        let written = |m: usize| {
            let m = score.staff_measure(*id, m);
            !m.is_silent() || !m.directions.is_empty() || m.repeats.is_some()
        };
        ms.clone().any(written) || pins.iter().any(|p| p.is_in(*id, ms))
    };
    let rows = 0..staves.len();
    rows.filter(|r| staves.iter().filter(|id| id.part == staves[*r].part).any(plays)).collect()
}

impl Layout {
    pub fn size(&self) -> Pt {
        self.size
    }
    pub fn staves(&self) -> &[StaffId] {
        &self.staves
    }
    /// Whether a staff is there to see in a measure, and not left out for being empty.
    pub fn shows(&self, staff: StaffId, measure: usize) -> bool {
        self.find(measure).is_some_and(|(s, u)| s.staves.iter().zip(&s.units[u].eng.staves).any(|(id, e)| *id == staff && !e.absent))
    }
    pub fn systems(&self) -> usize {
        self.systems.len()
    }
    /// Height of the tallest system.
    pub fn tallest(&self) -> f32 {
        self.systems.iter().map(|s| s.bottom - s.top).fold(0.0, f32::max)
    }
    /// The paper, when laid out in pages.
    pub fn pages(&self) -> Vec<Rect> {
        let Flow::Pages { width, height, .. } = self.flow else { return vec![] };
        (0..self.pages)
            .map(|p| {
                let y = p as f32 * (height + PAGE_GAP);
                Rect::new(0.0, y, width, y + height)
            })
            .collect()
    }

    /// Whether a part has its staff in a system of these measures. Two who may share one either do, or
    /// each have their own.
    fn has_staff(&self, part: usize, ms: &Range<usize>) -> bool {
        let shared = self.shared.iter().find(|s| (s.at..s.at + 3).contains(&part));
        shared.is_none_or(|s| s.apart[ms.clone()].contains(&true) == (part != s.at))
    }

    /// Which part of the score itself one in a condensed score stands for: of two, the first.
    pub fn source(&self, part: usize) -> usize {
        if let Some(s) = self.shared.iter().find(|s| (s.at..s.at + 3).contains(&part)) {
            return s.players[usize::from(part == s.at + 2)];
        }
        // The others are in order.
        let before = part - 3 * self.shared.iter().filter(|s| s.at < part).count();
        (0..).filter(|p| self.shared.iter().all(|s| !s.players.contains(p))).nth(before).unwrap_or(part)
    }

    /// Width taken by instrument names, brackets included.
    fn names_width(&self, score: &Score, full: bool) -> f32 {
        if self.view.parts.len() < 2 {
            return 0.0;
        }
        let width = |s: &str| text_width(Face::Roman, s, NAME_SIZE);
        let widest = |p: &usize| {
            let p = &score.parts[*p];
            let later = p.changes.iter().map(|c| width(&c.instrument.short));
            if full { width(&p.instrument.name) } else { later.fold(width(&p.instrument.short), f32::max) }
        };
        self.view.parts.iter().map(widest).fold(0.0, f32::max) + 3.5
    }

    /// Heights of the staves from the first one's top line, wide enough apart for their music.
    fn stack(&self, score: &Score, staves: &[StaffId], units: &[Unit], Marks { top, bottom, top_most, .. }: &Marks) -> (f32, Vec<f32>, f32) {
        let part = self.view.part().is_some();
        let paged = matches!(self.flow, Flow::Pages { .. });
        let measures = units.first().map_or(0, |u| u.measure)..units.last().map_or(0, |u| u.measure + u.eng.span);
        let room = |i: usize| {
            let here = measures.clone().filter(|_| paged).map(|m| score.room(staves[i], Some(m)).of(part)).find(|r| *r != 0);
            f32::from(score.room(staves[i], None).of(part) + here.unwrap_or(0)) / 10.0
        };
        let n = staves.len();
        let edges = |i: usize| barline(score.parts[staves[i].part].most_lines());
        let mut y = 0.0;
        let mut out = vec![0.0];
        for i in 1..n {
            let (a, b) = (staves[i - 1], staves[i]);
            let base: f32 = if a.part == b.part {
                6.0
            } else if score.parts[a.part].instrument.family == score.parts[b.part].instrument.family {
                5.0
            } else {
                7.5
            };
            let down = (edges(i - 1).1 + base - edges(i).0).max(bottom[i - 1] - top[i] + 1.0);
            // A beam between staves needs room for its stems.
            let beams = units.iter().flat_map(|u| u.eng.knees.iter().filter(|k| k.rows().1 == i).filter_map(|k| Some((k.rows().0, k.distance(&u.eng)?))));
            let down = beams.map(|(row, d)| out[row] + d - y).fold(down, f32::max);
            // Never over the staff before.
            y += (down + room(i)).max(edges(i - 1).1 - edges(i).0 + 1.0);
            out.push(y);
        }
        // Room above for measure numbers, tempo and rehearsal marks.
        ((top[0].min(-1.0) - 4.0).min(top_most - 2.5) - room(0).max(-3.0), out, y + bottom[n - 1])
    }

    fn continuous(&mut self, pass: &mut Pass) {
        let left = self.names_width(pass.score, true) + 1.0;
        let units: Vec<Unit> = (0..pass.score.measures.len())
            .map(|m| Unit { measure: m, eng: pass.measure(m, m == 0) })
            .collect();
        let mut x = vec![left];
        units.iter().for_each(|u| x.push(x[x.len() - 1] + u.eng.width(1.0)));
        let marks = self.marks(pass.score, &self.staves, &units, &x, 1.0, &Spans::new(pass.score, &self.staves));
        let (above, ys, below) = self.stack(pass.score, &self.staves, &units, &marks);
        let top = 2.0;
        let y0 = top - above;
        self.size = pt(x[x.len() - 1] + 4.0, y0 + below + 3.0);
        self.systems.push(System {
            staves: self.staves.clone(),
            units,
            right: x[x.len() - 1],
            x,
            stretch: 1.0,
            left,
            warning: vec![],
            staff_y: ys.iter().map(|y| y + y0).collect(),
            top,
            bottom: y0 + below,
            marks,
            turn: None,
        });
    }

    fn marks(&self, score: &Score, staves: &[StaffId], units: &[Unit], x: &[f32], stretch: f32, spans: &Spans) -> Marks {
        let numbered = matches!(self.flow, Flow::Continuous);
        Line { score, staves, units, x, stretch, numbered, concert: self.view.concert, part: self.view.part().is_some() }.place(spans)
    }

    fn wrapped(&mut self, pass: &mut Pass, width: f32, height: f32, margin: f32) {
        let paged = height.is_finite();
        let hides = paged && pass.score.style.hide_empty;
        let runs = condense(pass.score, &self.staves, paged && self.view.parts.len() == 1);
        let spans = Spans::new(pass.score, &self.staves);
        let mut i = 0;
        let mut y = margin + TITLE_HEIGHT;
        let mut page = 0;
        let part = self.view.part();
        let turn = |u: &Unit| turn_after(pass.score, part, u).filter(|_| paged);
        let page_top = |p: usize| if paged { p as f32 * (height + PAGE_GAP) } else { 0.0 };
        while i < runs.len() {
            let left = margin + self.names_width(pass.score, i == 0);
            let room = (width - margin - left).max(10.0);
            // Take measures while they fit at their natural width; always at least one.
            let mut units = vec![pass.unit(&runs[i], true)];
            let mut used = units[0].eng.width(1.0);
            i += 1;
            while i < runs.len() && units.last().and_then(turn).is_none() {
                let next = pass.unit(&runs[i], false);
                let w = next.eng.width(1.0);
                if used + w > room {
                    break;
                }
                used += w;
                units.push(next);
                i += 1;
            }
            // A new key or time to come takes room at the end, and may push a measure over.
            let ahead = |i: usize| runs.get(i).and_then(|r| warning(pass.score, &self.staves, pass.concert, r.start));
            let mut warn = ahead(i);
            while units.len() > 1 && warn.as_ref().is_some_and(|w| used + w.1 > room) {
                used -= units.pop().map_or(0.0, |u| u.eng.width(1.0));
                i -= 1;
                warn = ahead(i);
            }
            // Measures that share a sign to repeat what was before stay together where they can.
            let parts = |i: usize| runs.get(i).is_some_and(|r| self.staves.iter().any(|s| pass.score.parts_a_sign(*s, r.start)));
            if parts(i) && units.last().and_then(turn).is_none()
                && let Some(n) = (1..units.len().min(4)).find(|n| !parts(i - n))
            {
                units.truncate(units.len() - n);
                i -= n;
                warn = ahead(i);
            }
            let (mut warning, after) = warn.unwrap_or_default();
            let last = i == runs.len();
            let stretch = justify(&units, room - after, if last { 1.3 } else { f32::MAX });

            let mut x = vec![left];
            units.iter().for_each(|u| x.push(x[x.len() - 1] + u.eng.width(stretch)));
            let mut staves = self.staves.clone();
            let hides = hides && !self.systems.is_empty();
            if hides || !self.shared.is_empty() || staves.iter().any(|s| pass.score.is_extra(*s)) {
                let ms = units[0].measure..units.last().map_or(0, |u| u.measure + u.eng.span);
                let mut rows: Vec<usize> = (0..staves.len()).filter(|r| self.has_staff(staves[*r].part, &ms) && ms.clone().any(|m| pass.score.is_there(staves[*r], m))).collect();
                if hides {
                    let busy = busy(pass.score, &staves, &ms, &spans.pins);
                    // Where nobody plays, everybody rests.
                    if rows.iter().any(|r| busy.contains(r)) {
                        rows.retain(|r| busy.contains(r));
                    }
                }
                if rows.len() < staves.len() {
                    staves = rows.iter().map(|r| staves[*r]).collect();
                    if after > 0.0 {
                        warning = rows.iter().map(|r| std::mem::take(&mut warning[*r])).collect();
                    }
                    units.iter_mut().for_each(|u| u.eng = Rc::new(u.eng.only(&rows)));
                }
            }
            let marks = self.marks(pass.score, &staves, &units, &x, stretch, &spans);
            let (above, ys, below) = self.stack(pass.score, &staves, &units, &marks);
            let bottom_edge = page_top(page) + height - margin;
            let on_fresh_page = y == page_top(page) + margin || (page == 0 && self.systems.is_empty());
            if paged && y - above + below > bottom_edge && !on_fresh_page {
                page += 1;
                y = page_top(page) + margin;
            }

            let y0 = y - above;
            let turn = units.last().and_then(turn);
            self.systems.push(System {
                staves,
                units,
                turn,
                right: x[x.len() - 1] + after,
                x,
                stretch,
                left,
                warning,
                staff_y: ys.iter().map(|s| s + y0).collect(),
                top: y,
                bottom: y0 + below,
                marks,
            });
            y = y0 + below + 3.0;
            if turn == Some(Turn::Page) && i < runs.len() {
                page += 1;
                y = page_top(page) + margin;
            }
        }
        if paged {
            for p in 0..=page {
                self.spread(page_top(p), page_top(p) + height - margin);
            }
        }
        self.pages = page + 1;
        self.size = pt(width, if paged { page_top(page) + height } else { y + margin });
    }

    /// Moves the staves of an orchestra apart to fill the paper between two heights, if they nearly do.
    fn spread(&mut self, top: f32, bottom: f32) {
        let on_page: Vec<&mut System> = self.systems.iter_mut().filter(|s| (top..bottom).contains(&s.top)).collect();
        let Some(last) = on_page.last() else { return };
        let spare = bottom - last.bottom;
        let tallest = on_page.iter().map(|s| s.bottom - s.top).fold(0.0, f32::max);
        if on_page.iter().all(|s| s.staff_y.len() <= 8) || !(0.0..tallest).contains(&spare) {
            return;
        }
        // Systems move apart more than the staves in them, so that they stay easy to tell apart.
        let gaps: usize = on_page.iter().map(|s| s.staff_y.len() + 1).sum();
        let extra = (spare / (gaps - 2) as f32).min(3.0);
        let mut down = 0.0;
        for s in on_page {
            s.top += down;
            for y in &mut s.staff_y {
                *y += down;
                down += extra;
            }
            s.bottom += down - extra;
            down += extra;
        }
    }

    /// The ends of lines where a new line or page was asked for, just above the staff lines.
    pub fn turns(&self) -> impl Iterator<Item = (Pt, Turn)> {
        self.systems.iter().filter_map(|s| Some((pt(s.right, *s.staff_y.first()?), s.turn?)))
    }

    /// The staff place nearest a point.
    pub fn locate(&self, p: Pt) -> Option<Place> {
        let distance = |s: &System| (s.top - p.y).max(p.y - s.bottom).max(0.0);
        let si = (0..self.systems.len())
            .min_by(|a, b| distance(&self.systems[*a]).total_cmp(&distance(&self.systems[*b])))?;
        let sys = &self.systems[si];
        let u = sys.unit_at(p.x);
        let row = (0..sys.staff_y.len()).filter(|r| !sys.units[u].eng.staves[*r].absent).min_by(|a, b| {
            let d = |i: &usize| (sys.staff_y[*i] + 2.0 - p.y).abs();
            d(a).total_cmp(&d(b))
        })?;
        Some(Place {
            system: si,
            row,
            staff: sys.staves[row],
            measure: sys.units[u].measure,
            pos: ((p.y - sys.staff_y[row]) * 2.0).round() as i32,
            x: p.x,
        })
    }

    /// Where a line that lasts starts and ends, wherever those are.
    pub fn line_ends(&self, id: DirectionId) -> Option<[Pt; 2]> {
        let marks = self.systems.iter().flat_map(|s| s.marks.marks.iter().map(|m| (m, s.staff_y[m.row])));
        let mut of = marks.filter(|(m, _)| m.id == Some(id.into())).map(|(m, y)| (m, y + (m.top() + m.bottom()) / 2.0));
        let (first, y0) = of.next()?;
        let (last, y1) = of.next_back().unwrap_or((first, y0));
        // Beside words, not on them.
        let beside = if matches!(first.sign, Sign::Gradual(_)) { 0.7 } else { 0.0 };
        Some([pt(first.x0 - beside, y0), pt(last.x1, y1)])
    }

    /// The moment nearest to a point at which something on a staff starts, a beat does, or a measure
    /// ends.
    pub fn moment_near(&self, score: &Score, staff: StaffId, p: Pt) -> Option<(usize, Frac)> {
        let m = self.locate(p)?.measure;
        let info = score.measures.get(m)?;
        let mut all: Vec<Frac> = (0..VOICES).flat_map(|v| with_onsets(score.voice(staff, m, v)).map(|o| o.0)).collect();
        let (beat, late) = (info.time.beat(), score.late(m));
        let mut at = late.floor_to(beat);
        while at < late + info.len() {
            all.extend((at >= late).then(|| at - late));
            at += beat;
        }
        all.push(info.len());
        let near = all.into_iter().filter_map(|at| Some((at, (self.x_of(m, at)? - p.x).abs())));
        near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|n| (m, n.0))
    }

    fn find(&self, measure: usize) -> Option<(&System, usize)> {
        let si = self.systems.partition_point(|s| s.measures().end <= measure);
        let s = self.systems.get(si)?;
        let u = s.units.partition_point(|u| u.measure + u.eng.span <= measure);
        (u < s.units.len()).then_some((s, u))
    }

    /// Whether a note's stem points up, and the notes under the same beam, itself included.
    pub fn stem(&self, loc: Loc) -> Option<(bool, Vec<Loc>)> {
        let (s, u) = self.find(loc.measure)?;
        let unit = &s.units[u];
        let (row, c) = unit.eng.find(loc.staff, loc.voice, |c| c.at == loc.at)?;
        let staff = &unit.eng.staves[row];
        c.stem.as_ref().filter(|_| !staff.cue)?;
        let i = staff.chords.iter().position(|d| std::ptr::eq(d, c))?;
        if let Some(k) = unit.eng.knees.iter().find(|k| k.chords.contains(&(row, i))) {
            return Some((c.up, k.all(&unit.eng).map(|(_, c)| c.loc(unit.measure)).collect()));
        }
        let mates = staff.beams.iter().find(|b| b.chords.contains(&i)).map_or(vec![i], |b| b.chords.clone());
        Some((staff.chords[i].up, mates.into_iter().map(|i| staff.chords[i].loc(unit.measure)).collect()))
    }

    /// Where a note at this instant has its left edge.
    pub fn x_of(&self, measure: usize, at: Frac) -> Option<f32> {
        let (s, u) = self.find(measure)?;
        let eng = &s.units[u].eng;
        Some(s.x[u] + eng.x_at(at, &eng.xs(s.stretch)))
    }

    /// A line down the whole system at a moment, given as whole notes into a measure.
    pub fn line_at(&self, measure: usize, at: f64) -> Option<Rect> {
        let (s, u) = self.find(measure)?;
        let eng = &s.units[u].eng;
        let x = if eng.span > 1 {
            // Within a multi-measure rest, only its width tells the time.
            let whole = (eng.span as f64 * eng.len.to_f64()).max(1e-6);
            let into = (measure - s.units[u].measure) as f64 * eng.len.to_f64() + at;
            s.x[u] + (s.x[u + 1] - s.x[u]) * (into / whole).clamp(0.0, 1.0) as f32
        } else {
            s.x[u] + eng.x_at(Frac::new((at * 3840.0).round() as i64, 3840), &eng.xs(s.stretch))
        };
        let (top, bottom) = (s.staff_y.first()? - 2.0, s.staff_y.last()? + 6.0);
        Some(Rect::new(x, top, x, bottom))
    }

    /// The box of one staff in one measure, from top line to bottom line, if it is shown there.
    pub fn measure_rect(&self, staff: StaffId, measure: usize) -> Option<Rect> {
        let (s, u) = self.find(measure)?;
        let row = s.staves.iter().position(|x| *x == staff).filter(|r| !s.units[u].eng.staves[*r].absent)?;
        let y = s.staff_y[row];
        Some(Rect::new(s.x[u], y, s.x[u + 1], y + 4.0))
    }

    /// Top of the staff that shows `staff` in the system holding `measure`.
    pub fn staff_top(&self, staff: StaffId, measure: usize) -> Option<f32> {
        self.measure_rect(staff, measure).map(|r| r.min.y)
    }

    /// Top line of every staff in the only system of a continuous layout.
    pub fn staff_tops(&self) -> &[f32] {
        self.systems.first().map_or(&[], |s| &s.staff_y)
    }

    /// The note or rest nearest a point, within a radius.
    pub fn pick(&self, p: Pt, radius: f32) -> Option<Elem> {
        let mut best: Option<(f32, Elem)> = None;
        let mut offer = |d: f32, e: Elem| {
            if d <= radius && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, e));
            }
        };
        for s in self.systems.iter().filter(|s| s.top - 4.0 <= p.y && p.y <= s.bottom + 4.0) {
            let (a, b) = (s.unit_at(p.x - radius - 2.0), s.unit_at(p.x + radius + 2.0));
            for u in a..=b {
                let eng = &s.units[u].eng;
                let xs = eng.xs(s.stretch);
                for (staff, y) in eng.staves.iter().zip(&s.staff_y).filter(|(staff, _)| !staff.cue) {
                    for c in staff.chords.iter().flat_map(Chord::all) {
                        let x = s.x[u] + xs[c.col] + c.dx;
                        for h in &c.heads {
                            let centre = pt(x + h.dx + HEAD * c.scale / 2.0, y + h.pos as f32 / 2.0);
                            // Vertical distance matters more: neighbours are half a space apart.
                            let d = ((centre.x - p.x) * 0.8).hypot(centre.y - p.y);
                            offer(d, Elem { loc: c.loc(s.units[u].measure), grace: c.grace, pitch: Some(h.pitch) });
                        }
                        if let Some((_, dx, ry)) = c.rest {
                            let d = (x + dx + HEAD / 2.0 - p.x).hypot((y + ry - p.y).abs() * 0.7);
                            offer(d, Elem::new(c.loc(s.units[u].measure), None));
                        }
                    }
                }
            }
        }
        best.map(|b| b.1)
    }

    /// The dynamic, hairpin or words nearest a point, within a radius.
    pub fn pick_mark(&self, p: Pt, radius: f32) -> Option<MarkId> {
        let mut best: Option<(f32, MarkId)> = None;
        for s in self.systems.iter() {
            for m in &s.marks.marks {
                let Some(id) = m.id else { continue };
                let y = s.staff_y[m.row];
                let dx = (m.x0 - p.x).max(p.x - m.x1).max(0.0);
                let dy = (y + m.top() - p.y).max(p.y - y - m.bottom()).max(0.0);
                let d = dx.hypot(dy);
                if d <= radius && best.is_none_or(|(b, _)| d < b) {
                    best = Some((d, id));
                }
            }
        }
        for (id, r) in self.headings() {
            let d = (r.min.x - p.x).max(p.x - r.max.x).max(0.0).hypot((r.min.y - p.y).max(p.y - r.max.y).max(0.0));
            if d <= radius && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, MarkId::Heading(id)));
            }
        }
        for (id, c, _) in self.slurs() {
            let on = (0..=32).map(|i| bezier(&c, i as f32 / 32.0));
            let d = on.map(|q| (q.x - p.x).hypot(q.y - p.y)).fold(f32::MAX, f32::min);
            if d <= radius && best.is_none_or(|(b, _)| d < b) {
                best = Some((d, MarkId::Slur(id)));
            }
        }
        best.map(|b| b.1)
    }

    /// Where a staff can be taken hold of to move it: at the barline before a measure.
    pub fn staff_handle(&self, staff: StaffId, measure: usize) -> Option<Pt> {
        let (s, u) = self.find(measure)?;
        let row = s.staves.iter().position(|x| *x == staff)?;
        Some(pt(s.x[u], s.staff_y[row] + 2.0))
    }

    /// What stands above the staves for everyone, and the box around each.
    pub fn headings(&self) -> impl Iterator<Item = (HeadingId, Rect)> {
        self.systems.iter().flat_map(|s| {
            let y = s.staff_y.first().copied().unwrap_or_default();
            s.marks.over.iter().filter_map(move |o| Some((o.id?, Rect::new(o.x, y + o.y - 2.3, o.x + o.what.width(), y + o.y + 0.5))))
        })
    }

    /// Each slur, or each piece of one, and whether it starts and ends there.
    pub fn slurs(&self) -> impl Iterator<Item = (SlurId, [Pt; 4], [bool; 2])> {
        self.systems.iter().flat_map(|s| {
            let level = s.marks.slurs.iter().filter_map(|l| Some((l.id?, l.curve.map(|p| pt(p.x, p.y + s.staff_y[l.row])), l.ends)));
            level.chain(s.marks.crossings.iter().map(|c| (c.id, c.curve(|row| s.staff_y[row]), c.whole)))
        })
    }

    /// The syllable under a point, or nearly: its note and its verse.
    pub fn pick_syllable(&self, p: Pt, radius: f32) -> Option<(Loc, u8)> {
        let systems = self.systems.iter().filter(|s| s.top - 4.0 <= p.y && p.y <= s.bottom + 4.0);
        let marks = systems.flat_map(|s| s.marks.marks.iter().map(|m| (m, s.staff_y[m.row])));
        let near = marks.filter_map(|(m, y)| {
            let Sign::Syllable(_, loc, verse) = &m.sign else { return None };
            let dx = (m.x0 - p.x).max(p.x - m.x1).max(0.0);
            let dy = (y + m.top() - p.y).max(p.y - y - m.bottom()).max(0.0);
            Some((dx.hypot(dy), (*loc, *verse)))
        });
        near.filter(|n| n.0 <= radius).min_by(|a, b| a.0.total_cmp(&b.0)).map(|n| n.1)
    }

    /// The box around a hairpin or words, or the first piece of one broken over systems.
    pub fn mark_rect(&self, id: impl Into<MarkId>) -> Option<Rect> {
        let id = id.into();
        self.systems.iter().find_map(|s| {
            let m = s.marks.marks.iter().find(|m| m.id == Some(id))?;
            let y = s.staff_y[m.row];
            Some(Rect::new(m.x0, y + m.top(), m.x1, y + m.bottom()))
        })
    }

    /// The centre of a drawn note or rest.
    pub fn position(&self, e: Elem) -> Option<Pt> {
        let (s, u) = self.find(e.loc.measure)?;
        let (row, c) = s.units[u].eng.find(e.loc.staff, e.loc.voice, |c| c.at == e.loc.at)?;
        if s.units[u].eng.staves[row].cue {
            return None;
        }
        let y = s.staff_y[row];
        let mine = c.all().filter(|c| c.grace == e.grace);
        let found = { mine }.find_map(|c| Some((c, c.heads.iter().find(|h| Some(h.pitch) == e.pitch)?)));
        let c = found.map_or(c, |f| f.0);
        let x = s.x[u] + s.units[u].eng.xs(s.stretch)[c.col] + c.dx;
        let head = found.map(|f| f.1);
        let (dx, dy) = head.map_or((c.rest.map_or(0.0, |r| r.1), 2.0), |h| (h.dx, h.pos as f32 / 2.0));
        Some(pt(x + dx + HEAD * c.scale / 2.0, y + dy))
    }
}

fn justify(units: &[Unit], room: f32, max: f32) -> f32 {
    let width = |s: f32| units.iter().map(|u| u.eng.width(s)).sum::<f32>();
    let (mut lo, mut hi) = (1.0, 1.0);
    while width(hi) < room && hi < 64.0 {
        hi *= 2.0;
    }
    for _ in 0..24 {
        let mid = (lo + hi) / 2.0;
        if width(mid) < room { lo = mid } else { hi = mid }
    }
    lo.min(max)
}

/// A spot on a staff, found from a point.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub system: usize,
    /// From the top of the system.
    pub row: usize,
    pub staff: StaffId,
    pub measure: usize,
    /// Half spaces below the top line.
    pub pos: i32,
    pub x: f32,
}

impl Place {
    /// The written staff step here, given the clef at some moment in the measure. Under an octave
    /// line, that is as if there were none.
    pub fn written_diatonic(&self, score: &Score, at: Frac) -> i32 {
        score.clef_on(self.staff, self.measure, at).top_line() - self.pos + 7 * i32::from(score.octave_on(self.staff, self.measure, at))
    }
    /// The instant nearest the point at which a note of this length could be written.
    pub fn snap(&self, layout: &Layout, score: &Score, voice: usize, dur: Dur) -> Option<Loc> {
        let loc = |at| Loc { staff: self.staff, measure: self.measure, voice, at };
        slots(score, self.staff, self.measure, voice, dur)
            .into_iter()
            .filter_map(|at| Some((at, layout.x_of(self.measure, at)? + HEAD / 2.0)))
            .min_by(|a, b| (a.1 - self.x).abs().total_cmp(&(b.1 - self.x).abs()))
            .map(|(at, _)| loc(at))
    }
}

/// The instants in a measure at which a note of this length can be written: where something
/// starts already, and evenly through any rest.
pub fn slots(score: &Score, staff: StaffId, measure: usize, voice: usize, dur: Dur) -> Vec<Frac> {
    let len = score.measures[measure].len();
    let events = score.voice(staff, measure, voice);
    let step = dur.tuplet.map_or(Base::len(dur.base), |t| dur.base.len() * Frac::new(t.normal.into(), 1));
    let through = |from: Frac, to: Frac, out: &mut Vec<Frac>| {
        let mut at = from.floor_to(step);
        while at < to {
            if at > from {
                out.push(at);
            }
            at += step;
        }
    };
    let mut out = Vec::new();
    if events.is_empty() {
        out.push(Frac::ZERO);
        through(Frac::ZERO, len, &mut out);
    }
    for (at, e) in with_onsets(events) {
        out.push(at);
        if e.is_rest() && e.dur.tuplet.is_none() {
            through(at, at + e.dur.len(), &mut out);
        }
    }
    // A plain value may start in a rest one step long that began earlier; tuplets may not
    // overrun the barline.
    if let Some(t) = dur.tuplet {
        let onsets: Vec<Frac> = with_onsets(events).map(|(at, _)| at).collect();
        let groups = tuplet_groups(events);
        let within = |at: &Frac| groups.iter().any(|(r, _)| onsets[r.clone()][1..].contains(at));
        out.retain(|at| within(at) || *at + dur.written() * Frac::new(t.normal.into(), 1) <= len);
    }
    out
}
