//! Writes a paged layout as PDF. Glyphs become reusable vector forms, so nothing depends on
//! fonts being installed.

use crate::font::{Face, Seg, glyph};
use crate::layout::Layout;
use crate::scene::{Rect, Shape, lens};
use score::Score;
use std::collections::BTreeMap;
use std::fmt::Write as _;

struct Writer {
    out: Vec<u8>,
    offsets: Vec<usize>,
}

impl Writer {
    fn reserve(&mut self) -> usize {
        self.offsets.push(0);
        self.offsets.len()
    }
    fn object(&mut self, id: usize, body: &[u8]) {
        self.offsets[id - 1] = self.out.len();
        self.out.extend(format!("{id} 0 obj\n").bytes());
        self.out.extend(body);
        self.out.extend(b"\nendobj\n");
    }
    fn stream(&mut self, id: usize, dict: &str, data: &str) {
        let data = miniz_oxide::deflate::compress_to_vec_zlib(data.as_bytes(), 6);
        let mut body =
            format!("<< {dict} /Filter /FlateDecode /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend(data);
        body.extend(b"\nendstream");
        self.object(id, &body);
    }
}

/// One part, or the full score, laid out with [`Flow::Pages`](crate::Flow::Pages).
pub struct Sheets {
    pub name: String,
    pub layout: Layout,
    /// The height of a staff space.
    pub space_mm: f32,
}

/// Writes characters as PDF does.
fn text(s: &str) -> String {
    let hex: String = s.encode_utf16().map(|u| format!("{u:04X}")).collect();
    format!("<FEFF{hex}>")
}

/// Renders one layout.
pub fn pdf(sheets: &Sheets, score: &Score) -> Vec<u8> {
    write(std::slice::from_ref(sheets), score)
}

/// Renders several layouts one after another, with a list of them. Each starts on a right-hand page
/// when printed on both sides, after an empty page if need be.
pub fn pdf_of_all(sheets: &[Sheets], score: &Score) -> Vec<u8> {
    write(sheets, score)
}

fn write(all: &[Sheets], score: &Score) -> Vec<u8> {
    let mut w = Writer { out: b"%PDF-1.5\n%\xE2\xE3\xCF\xD3\n".to_vec(), offsets: vec![] };
    let (catalog, tree, info) = (w.reserve(), w.reserve(), w.reserve());
    let mut forms: BTreeMap<(u8, char), usize> = BTreeMap::new();
    let mut kids: Vec<String> = Vec::new();
    // The name and first page of each.
    let mut starts: Vec<(&str, usize)> = Vec::new();

    let pages = all.iter().flat_map(|s| s.layout.pages().into_iter().enumerate().map(move |(i, page)| (s, i, page)));
    let mut size = String::new();
    for (Sheets { name, layout, space_mm }, i, page) in pages {
        let k = space_mm * 72.0 / 25.4;
        if i == 0 {
            if kids.len() % 2 == 1 {
                let id = w.reserve();
                w.object(id, format!("<< /Type /Page /Parent {tree} 0 R {size} /Resources << >> >>").as_bytes());
                kids.push(format!("{id} 0 R"));
            }
            starts.push((name, kids.len()));
        }
        let scene = layout.draw(score, page);
        // Shapes are in spaces with y down; the page is in points with y up.
        let height = (page.max.y - page.min.y) * k;
        let mut c = format!("{k:.4} 0 0 {:.4} 0 {:.3} cm\n", -k, height + page.min.y * k);
        let mut used = BTreeMap::new();
        for item in &scene.items {
            let _ = match item.shape {
                Shape::Glyph { face, ch, at, size, stretch } => {
                    let id = *forms.entry((face as u8, ch)).or_insert_with(|| w.reserve());
                    used.insert(id, ());
                    writeln!(c, "q {size:.3} 0 0 {:.3} {:.3} {:.3} cm /G{id} Do Q", size * stretch, at.x, at.y)
                }
                // Thin rules are stroked: viewers keep hairline strokes visible at any zoom, but
                // may drop fills thinner than a pixel.
                Shape::Quad(p) if p[0].y == p[1].y && p[2].y - p[1].y < 0.2 => {
                    let (w, y) = (p[2].y - p[1].y, (p[1].y + p[2].y) / 2.0);
                    writeln!(c, "{w:.3} w {:.3} {y:.3} m {:.3} {y:.3} l S", p[0].x, p[1].x)
                }
                Shape::Quad(p) if p[1].x == p[2].x && p[1].x - p[0].x < 0.2 => {
                    let (w, x) = (p[1].x - p[0].x, (p[0].x + p[1].x) / 2.0);
                    writeln!(c, "{w:.3} w {x:.3} {:.3} m {x:.3} {:.3} l S", p[0].y, p[2].y)
                }
                Shape::Quad(p) => writeln!(
                    c,
                    "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l {:.3} {:.3} l f",
                    p[0].x, p[0].y, p[1].x, p[1].y, p[2].x, p[2].y, p[3].x, p[3].y
                ),
                Shape::Curve { p, thickness } => {
                    let (a, b) = lens(&p, thickness);
                    writeln!(
                        c,
                        "{:.3} {:.3} m {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} c f",
                        a[0].x, a[0].y, a[1].x, a[1].y, a[2].x, a[2].y, a[3].x, a[3].y, b[2].x, b[2].y,
                        b[1].x, b[1].y, b[0].x, b[0].y
                    )
                }
            };
        }
        let (content, id) = (w.reserve(), w.reserve());
        w.stream(content, "", &c);
        let names: String = used.keys().map(|g| format!("/G{g} {g} 0 R ")).collect();
        let width = (page.max.x - page.min.x) * k;
        size = format!("/MediaBox [0 0 {width:.2} {height:.2}]");
        w.object(id, format!(
            "<< /Type /Page /Parent {tree} 0 R {size} /Contents {content} 0 R \
             /Resources << /XObject << {names}>> >> >>"
        ).as_bytes());
        kids.push(format!("{id} 0 R"));
    }

    for ((face, ch), id) in &forms {
        let face = [Face::Music, Face::Roman, Face::Italic, Face::Bold][*face as usize];
        let g = glyph(face, *ch);
        let mut c = String::new();
        for s in &g.outline {
            let _ = match s {
                Seg::Move(p) => writeln!(c, "{:.4} {:.4} m", p.x, p.y),
                Seg::Line(p) => writeln!(c, "{:.4} {:.4} l", p.x, p.y),
                Seg::Cubic(a, b, p) => {
                    writeln!(c, "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c", a.x, a.y, b.x, b.y, p.x, p.y)
                }
                Seg::Close => writeln!(c, "h"),
            };
        }
        if !c.is_empty() {
            c.push('f');
        }
        let b = g.bounds.unwrap_or(Rect::new(0.0, 0.0, 1.0, 1.0));
        let dict = format!(
            "/Type /XObject /Subtype /Form /BBox [{:.3} {:.3} {:.3} {:.3}]",
            b.min.x - 0.1, b.min.y - 0.1, b.max.x + 0.1, b.max.y + 0.1
        );
        w.stream(*id, &dict, &c);
    }

    // The list of parts that viewers show beside the pages.
    let mut list = String::new();
    if starts.len() > 1 {
        let root = w.reserve();
        let ids: Vec<usize> = starts.iter().map(|_| w.reserve()).collect();
        for (i, (name, page)) in starts.iter().enumerate() {
            let before = i.checked_sub(1).map_or(String::new(), |b| format!("/Prev {} 0 R ", ids[b]));
            let after = ids.get(i + 1).map_or(String::new(), |a| format!("/Next {a} 0 R "));
            w.object(ids[i], format!("<< /Title {} /Parent {root} 0 R {before}{after}/Dest [{} /Fit] >>", text(name), kids[*page]).as_bytes());
        }
        let (first, last) = (ids[0], ids[ids.len() - 1]);
        w.object(root, format!("<< /Type /Outlines /First {first} 0 R /Last {last} 0 R /Count {} >>", ids.len()).as_bytes());
        list = format!(" /Outlines {root} 0 R /PageMode /UseOutlines");
    }
    w.object(info, format!("<< /Title {} /Producer (fullscore) >>", text(&score.header.title)).as_bytes());
    w.object(tree, format!("<< /Type /Pages /Count {} /Kids [{}] >>", kids.len(), kids.join(" ")).as_bytes());
    w.object(catalog, format!("<< /Type /Catalog /Pages {tree} 0 R{list} >>").as_bytes());
    let start = w.out.len();
    let mut end = format!("xref\n0 {}\n0000000000 65535 f \n", w.offsets.len() + 1);
    for o in &w.offsets {
        let _ = writeln!(end, "{o:010} 00000 n ");
    }
    let _ = write!(
        end,
        "trailer\n<< /Size {} /Root {catalog} 0 R /Info {info} 0 R >>\nstartxref\n{start}\n%%EOF\n",
        w.offsets.len() + 1
    );
    w.out.extend(end.bytes());
    w.out
}
