use crate::font::{self, Face};
use score::{GraceId, Loc, MarkId, Pitch};

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Pt {
    pub x: f32,
    pub y: f32,
}

pub fn pt(x: f32, y: f32) -> Pt {
    Pt { x, y }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub min: Pt,
    pub max: Pt,
}

impl Rect {
    pub const EVERYTHING: Rect =
        Rect { min: Pt { x: f32::MIN, y: f32::MIN }, max: Pt { x: f32::MAX, y: f32::MAX } };
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Rect { min: pt(x0, y0), max: pt(x1, y1) }
    }
    pub fn intersects(&self, o: &Rect) -> bool {
        self.min.x <= o.max.x && o.min.x <= self.max.x && self.min.y <= o.max.y && o.min.y <= self.max.y
    }
}

/// The thing in the score a shape stands for. `pitch` is sounding, and absent for rests.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Elem {
    pub loc: Loc,
    /// Set for a grace of the note at `loc`.
    pub grace: Option<GraceId>,
    pub pitch: Option<Pitch>,
}

impl Elem {
    /// A note of the event itself, or a rest.
    pub fn new(loc: Loc, pitch: Option<Pitch>) -> Elem {
        Elem { loc, grace: None, pitch }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    /// `size` is the em in staff spaces; `stretch` scales the height alone, for braces.
    Glyph { face: Face, ch: char, at: Pt, size: f32, stretch: f32 },
    /// A filled convex quadrilateral: every line, stem and beam.
    Quad([Pt; 4]),
    /// A slur or tie: a cubic curve, thickest in the middle.
    Curve { p: [Pt; 4], thickness: f32 },
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Item {
    pub shape: Shape,
    pub elem: Option<Elem>,
    /// The dynamic, hairpin or words this belongs to.
    pub mark: Option<MarkId>,
}

/// Shapes in painting order.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub items: Vec<Item>,
}

/// Music glyphs are drawn so that one em is the height of a staff.
pub const MUSIC: f32 = 4.0;

impl Scene {
    /// Everything shrunk towards a point.
    pub(crate) fn shrink(&mut self, to: Pt, k: f32) {
        let near = |p: Pt| pt(to.x + (p.x - to.x) * k, to.y + (p.y - to.y) * k);
        for i in &mut self.items {
            match &mut i.shape {
                Shape::Glyph { at, size, .. } => (*at, *size) = (near(*at), *size * k),
                Shape::Quad(p) => *p = p.map(near),
                Shape::Curve { p, thickness } => (*p, *thickness) = (p.map(near), *thickness * k),
            }
        }
    }
    pub(crate) fn push(&mut self, shape: Shape, elem: Option<Elem>) {
        self.items.push(Item { shape, elem, mark: None });
    }
    pub(crate) fn music(&mut self, ch: char, x: f32, y: f32, scale: f32, elem: Option<Elem>) {
        let size = MUSIC * scale;
        self.push(Shape::Glyph { face: Face::Music, ch, at: pt(x, y), size, stretch: 1.0 }, elem);
    }
    pub(crate) fn hline(&mut self, x0: f32, x1: f32, y: f32, w: f32, elem: Option<Elem>) {
        self.rect(x0, y - w / 2.0, x1, y + w / 2.0, elem);
    }
    pub(crate) fn vline(&mut self, x: f32, y0: f32, y1: f32, w: f32, elem: Option<Elem>) {
        self.rect(x - w / 2.0, y0, x + w / 2.0, y1, elem);
    }
    /// A straight line of any slope.
    pub(crate) fn line(&mut self, a: Pt, b: Pt, w: f32) {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let k = w / 2.0 / dx.hypot(dy).max(1e-6);
        let (nx, ny) = (-dy * k, dx * k);
        let p = [pt(a.x + nx, a.y + ny), pt(a.x - nx, a.y - ny), pt(b.x - nx, b.y - ny), pt(b.x + nx, b.y + ny)];
        self.push(Shape::Quad(p), None);
    }
    pub(crate) fn rect(&mut self, x0: f32, y0: f32, x1: f32, y1: f32, elem: Option<Elem>) {
        self.push(Shape::Quad([pt(x0, y0), pt(x1, y0), pt(x1, y1), pt(x0, y1)]), elem);
    }
    /// Draws text with its baseline at `y`. `align` is 0 for left, 0.5 for centred, 1 for right.
    pub(crate) fn text(&mut self, face: Face, s: &str, x: f32, y: f32, size: f32, align: f32) {
        let mut x = x - font::text_width(face, s, size) * align;
        for run in font::text_run(face, s, size) {
            let at = pt(x, y + run.dy);
            self.push(Shape::Glyph { face: run.face, ch: run.ch, at, size: run.size, stretch: 1.0 }, None);
            x += run.advance;
        }
    }
}

/// The direction square to the way from one point to another: down, if that goes right.
pub fn across(a: Pt, b: Pt) -> Pt {
    let len = (b.x - a.x).hypot(b.y - a.y).max(0.001);
    pt((a.y - b.y) / len, (b.x - a.x) / len)
}

/// The two edges of a curve that swells to `thickness` in the middle.
pub fn lens(p: &[Pt; 4], thickness: f32) -> ([Pt; 4], [Pt; 4]) {
    // Offsetting both control points by d moves the middle by three quarters of d.
    let d = thickness * 2.0 / 3.0;
    let across = across(p[0], p[3]);
    let edge = |d: f32| [p[0], pt(p[1].x + across.x * d, p[1].y + across.y * d), pt(p[2].x + across.x * d, p[2].y + across.y * d), p[3]];
    (edge(-d), edge(d))
}
