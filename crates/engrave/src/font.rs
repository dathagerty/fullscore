//! Glyph outlines and metrics from the bundled fonts.

use crate::scene::{Pt, Rect, pt};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    /// Bravura, the SMuFL reference font.
    Music,
    Roman,
    Italic,
    Bold,
}

impl Face {
    fn data(self) -> &'static [u8] {
        match self {
            Face::Music => include_bytes!("../../../assets/fonts/Bravura.otf"),
            Face::Roman => include_bytes!("../../../assets/fonts/OldStandard-400-normal.ttf"),
            Face::Italic => include_bytes!("../../../assets/fonts/OldStandard-400-italic.ttf"),
            Face::Bold => include_bytes!("../../../assets/fonts/OldStandard-700-normal.ttf"),
        }
    }
}

/// Outline segments, in ems with `y` downwards and the origin on the baseline.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Seg {
    Move(Pt),
    Line(Pt),
    Cubic(Pt, Pt, Pt),
    Close,
}

#[derive(Debug, Default)]
pub struct Glyph {
    pub outline: Vec<Seg>,
    /// In ems. Empty glyphs have a zero box.
    pub bounds: Option<Rect>,
    pub advance: f32,
}

struct Builder {
    k: f32,
    last: Pt,
    out: Vec<Seg>,
}

impl Builder {
    fn p(&self, x: f32, y: f32) -> Pt {
        pt(x * self.k, -y * self.k)
    }
}

impl ttf_parser::OutlineBuilder for Builder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.last = self.p(x, y);
        self.out.push(Seg::Move(self.last));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.last = self.p(x, y);
        self.out.push(Seg::Line(self.last));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (a, c, b) = (self.last, self.p(x1, y1), self.p(x, y));
        let toward = |e: Pt| pt(e.x + (c.x - e.x) * 2.0 / 3.0, e.y + (c.y - e.y) * 2.0 / 3.0);
        self.out.push(Seg::Cubic(toward(a), toward(b), b));
        self.last = b;
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.last = self.p(x, y);
        self.out.push(Seg::Cubic(self.p(x1, y1), self.p(x2, y2), self.last));
    }
    fn close(&mut self) {
        self.out.push(Seg::Close);
    }
}

type Cache = RefCell<HashMap<(Face, char), Rc<Glyph>>>;

thread_local! {
    static CACHE: Cache = RefCell::default();
    static FACES: RefCell<HashMap<Face, Rc<ttf_parser::Face<'static>>>> = RefCell::default();
}

fn load(face: Face, ch: char) -> Option<Glyph> {
    let f = FACES.with_borrow_mut(|faces| {
        faces
            .entry(face)
            .or_insert_with(|| {
                Rc::new(ttf_parser::Face::parse(face.data(), 0).expect("the bundled fonts are valid"))
            })
            .clone()
    });
    // A letter the text fonts lack shows as a box, so that nobody prints a gap unawares.
    let unseen = ch.is_whitespace() || ch.is_control() || matches!(ch, '\u{200B}'..='\u{200F}' | '\u{FE00}'..='\u{FE0F}');
    let stand_in = (face != Face::Music && !unseen).then_some(ttf_parser::GlyphId(0));
    let id = f.glyph_index(ch).or(stand_in)?;
    let k = 1.0 / f.units_per_em() as f32;
    let mut b = Builder { k, last: Pt::default(), out: vec![] };
    let bounds = f.outline_glyph(id, &mut b).map(|r| {
        Rect::new(r.x_min as f32 * k, -r.y_max as f32 * k, r.x_max as f32 * k, -r.y_min as f32 * k)
    });
    Some(Glyph { outline: b.out, bounds, advance: f.glyph_hor_advance(id).unwrap_or(0) as f32 * k })
}

/// A glyph by character. Signs the music font lacks come back empty.
pub fn glyph(face: Face, ch: char) -> Rc<Glyph> {
    CACHE.with_borrow_mut(|c| {
        c.entry((face, ch)).or_insert_with(|| Rc::new(load(face, ch).unwrap_or_default())).clone()
    })
}

/// Bounds of a music glyph in staff spaces at normal size.
pub fn music_bounds(ch: char) -> Rect {
    glyph(Face::Music, ch).bounds.map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |b| {
        Rect::new(b.min.x * 4.0, b.min.y * 4.0, b.max.x * 4.0, b.max.y * 4.0)
    })
}

pub struct Run {
    pub face: Face,
    pub ch: char,
    pub size: f32,
    pub dy: f32,
    pub advance: f32,
}

/// Text fonts have no usable accidentals or note signs, so those come from the music font.
pub fn text_run(face: Face, s: &str, size: f32) -> impl Iterator<Item = Run> + '_ {
    s.chars().map(move |c| {
        let music = match c {
            '♭' => Some(('\u{E260}', 0.85, -0.2)),
            '♮' => Some(('\u{E261}', 0.75, -0.3)),
            '♯' => Some(('\u{E262}', 0.75, -0.3)),
            // A tie between vowels, which text fonts lack.
            '‿' => Some(('\u{E551}', 1.0, 0.0)),
            '♩' => Some(('\u{ECA5}', 1.1, 0.0)),
            _ => None,
        };
        match music {
            Some((ch, k, dy)) => {
                let b = glyph(Face::Music, ch).bounds.map_or(0.0, |b| b.max.x);
                Run { face: Face::Music, ch, size: size * k, dy: dy * size, advance: (b * k + 0.06) * size }
            }
            None => Run { face, ch: c, size, dy: 0.0, advance: glyph(face, c).advance * size },
        }
    })
}

/// Width of a line of text whose em is `size`.
pub fn text_width(face: Face, s: &str, size: f32) -> f32 {
    text_run(face, s, size).map(|r| r.advance).sum()
}
