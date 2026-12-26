//! Paints engraved scenes as antialiased triangles.
//!
//! Glyph outlines are triangulated once per level of detail and reused at any position, with a
//! one-pixel transparent fringe along every edge in place of multisampling.

use eframe::egui::{Color32, Mesh, Pos2, Vec2, epaint::Vertex, epaint::WHITE_UV, pos2, vec2};
use engrave::{Face, Item, Pt, Scene, Seg, Shape, bezier, glyph, lens, across};
use lyon_tessellation as lyon;
use std::collections::HashMap;
use std::rc::Rc;

struct GlyphMesh {
    /// Position in ems, and outward normal (zero for interior points).
    points: Vec<(Vec2, Vec2)>,
    triangles: Vec<u32>,
    /// Closed runs of `points` along the outline.
    contours: Vec<std::ops::Range<u32>>,
}

/// Maps scene coordinates to the screen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Camera {
    /// Where the scene's origin lands, in points.
    pub origin: Pos2,
    /// Points per staff space.
    pub zoom: f32,
}

impl Camera {
    pub fn to_screen(self, p: Pt) -> Pos2 {
        self.origin + vec2(p.x, p.y) * self.zoom
    }
    pub fn to_scene(self, p: Pos2) -> Pt {
        let v = (p - self.origin) / self.zoom;
        engrave::pt(v.x, v.y)
    }
    pub fn view(self, r: eframe::egui::Rect) -> engrave::Rect {
        engrave::Rect { min: self.to_scene(r.min), max: self.to_scene(r.max) }
    }
}

#[derive(Default)]
pub struct Painter {
    glyphs: HashMap<(Face, char, u32), Rc<GlyphMesh>>,
}

fn vertex(pos: Pos2, color: Color32) -> Vertex {
    Vertex { pos, uv: WHITE_UV, color }
}

impl Painter {
    /// Adds a scene to a mesh. `pixel` is the size of a physical pixel in points.
    pub fn scene(&mut self, scene: &Scene, cam: Camera, pixel: f32, mesh: &mut Mesh, color: impl Fn(&Item) -> Color32) {
        for item in &scene.items {
            let c = color(item);
            match item.shape {
                Shape::Glyph { face, ch, at, size, stretch } => {
                    let size = size * cam.zoom;
                    self.glyph(face, ch, cam.to_screen(at), vec2(size, size * stretch), pixel, c, mesh);
                }
                Shape::Quad(p) => quad(p.map(|p| cam.to_screen(p)), pixel, c, mesh),
                Shape::Curve { p, thickness } => curve(&p, thickness, cam, pixel, c, mesh),
            }
        }
    }

    /// Adds one glyph with its origin at `at`; `em` is the em size in points.
    #[allow(clippy::too_many_arguments)]
    pub fn glyph(&mut self, face: Face, ch: char, at: Pos2, em: Vec2, pixel: f32, color: Color32, mesh: &mut Mesh) {
        // Detail doubles with each doubling of size on screen.
        let level = (em.x.max(em.y) / pixel).max(8.0).log2().ceil() as u32;
        let g = self
            .glyphs
            .entry((face, ch, level))
            .or_insert_with(|| Rc::new(triangulate(face, ch, 0.2 / (1u32 << level) as f32)));
        let base = mesh.vertices.len() as u32;
        let half = pixel * 0.5;
        mesh.vertices.extend(g.points.iter().map(|(p, n)| vertex(at + *p * em - *n * half, color)));
        mesh.indices.extend(g.triangles.iter().map(|i| base + i));
        for run in &g.contours {
            let ring = mesh.vertices.len() as u32;
            mesh.vertices.extend(
                g.points[run.start as usize..run.end as usize]
                    .iter()
                    .map(|(p, n)| vertex(at + *p * em + *n * half, Color32::TRANSPARENT)),
            );
            fringe(base + run.start, ring, run.len() as u32, true, mesh);
        }
    }
}

/// Joins an outline to its transparent copy.
fn fringe(inner: u32, outer: u32, n: u32, closed: bool, mesh: &mut Mesh) {
    for i in 0..if closed { n } else { n - 1 } {
        let j = (i + 1) % n;
        mesh.indices.extend([inner + i, outer + i, outer + j, inner + i, outer + j, inner + j]);
    }
}

fn quad(mut p: [Pos2; 4], pixel: f32, color: Color32, mesh: &mut Mesh) {
    let snap = |v: f32| (v / pixel).round() * pixel;
    let (w, h) = ((p[1] - p[0]).length(), (p[2] - p[1]).length());
    let upright = p[0].y == p[1].y && p[1].x == p[2].x;
    // Thin upright rules land on whole pixels, so that all five staff lines look alike.
    if upright && w.min(h) < 4.0 * pixel {
        let mut color = color;
        let thin = w.min(h);
        let t = snap(thin).max(pixel);
        if thin < pixel {
            color = color.gamma_multiply((thin / pixel).max(0.35));
        }
        if h <= w {
            let y = snap((p[0].y + p[2].y - t) / 2.0);
            (p[0].y, p[1].y, p[2].y, p[3].y) = (y, y, y + t, y + t);
        } else {
            let x = snap((p[0].x + p[1].x - t) / 2.0);
            (p[0].x, p[3].x, p[1].x, p[2].x) = (x, x, x + t, x + t);
        }
        let base = mesh.vertices.len() as u32;
        mesh.vertices.extend(p.map(|p| vertex(p, color)));
        mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
        return;
    }
    let pts: Vec<Vec2> = p.iter().map(|p| p.to_vec2()).collect();
    let normals = normals(&pts, orientation(&pts));
    let base = mesh.vertices.len() as u32;
    for s in [-0.5, 0.5] {
        let c = if s < 0.0 { color } else { Color32::TRANSPARENT };
        mesh.vertices.extend(p.iter().zip(&normals).map(|(p, n)| vertex(*p + *n * s * pixel, c)));
    }
    mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| base + i));
    fringe(base, base + 4, 4, true, mesh);
}

fn curve(p: &[Pt; 4], thickness: f32, cam: Camera, pixel: f32, color: Color32, mesh: &mut Mesh) {
    let length = (cam.to_screen(p[3]) - cam.to_screen(p[0])).length();
    let n = ((length / pixel / 10.0) as usize).clamp(10, 60);
    let (a, b) = lens(p, thickness);
    let base = mesh.vertices.len() as u32;
    // Four rows: fringe, edge, edge, fringe. Never thinner than half a pixel.
    let half = pixel * 0.5;
    for i in 0..=n {
        let t = i as f32 / n as f32;
        let (top, bottom) = (cam.to_screen(bezier(&a, t)), cam.to_screen(bezier(&b, t)));
        // Square to the way it goes here: down, where it goes right.
        let way = across(bezier(p, (t - 0.02).max(0.0)), bezier(p, (t + 0.02).min(1.0)));
        let down = vec2(way.x, way.y);
        let wide = |top: Pos2, bottom: Pos2| (bottom - top).dot(down);
        let slack = down * (half - wide(top, bottom) / 2.0).max(0.0);
        let (top, bottom) = (top - slack, bottom + slack);
        let inside = down * half.min(wide(top, bottom) / 2.0);
        mesh.vertices.extend([
            vertex(top - down * half, Color32::TRANSPARENT),
            vertex(top + inside, color),
            vertex(bottom - inside, color),
            vertex(bottom + down * half, Color32::TRANSPARENT),
        ]);
    }
    for i in 0..n as u32 {
        for row in 0..3 {
            let k = base + i * 4 + row;
            mesh.indices.extend([k, k + 4, k + 5, k, k + 5, k + 1]);
        }
    }
}

fn orientation(p: &[Vec2]) -> f32 {
    let area: f32 = (0..p.len()).map(|i| {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        a.x * b.y - b.x * a.y
    }).sum();
    area
}

/// Outward normals, scaled so that moving points along them moves edges by one unit.
fn normals(p: &[Vec2], orientation: f32) -> Vec<Vec2> {
    let n = p.len();
    let sign = if orientation >= 0.0 { 1.0 } else { -1.0 };
    let edge = |i: usize| {
        let d = (p[(i + 1) % n] - p[i]).normalized();
        vec2(d.y, -d.x) * sign
    };
    (0..n)
        .map(|i| {
            let (a, b) = (edge((i + n - 1) % n), edge(i));
            // Limit the miter at sharp corners.
            (a + b) / (1.0 + a.dot(b)).max(0.4)
        })
        .collect()
}

fn triangulate(face: Face, ch: char, tolerance: f32) -> GlyphMesh {
    let g = glyph(face, ch);
    let mut contours: Vec<Vec<Vec2>> = Vec::new();
    let v = |p: Pt| vec2(p.x, p.y);
    for s in &g.outline {
        match *s {
            Seg::Move(p) => contours.push(vec![v(p)]),
            Seg::Line(p) => contours.last_mut().into_iter().for_each(|c| c.push(v(p))),
            Seg::Cubic(a, b, p) => {
                let Some(c) = contours.last_mut() else { continue };
                let from = c[c.len() - 1];
                let from = engrave::pt(from.x, from.y);
                let bend = (v(from) - v(a) * 2.0 + v(b)).length().max((v(a) - v(b) * 2.0 + v(p)).length());
                let n = (bend * 0.75 / tolerance).sqrt().ceil().clamp(1.0, 32.0) as usize;
                c.extend((1..=n).map(|i| v(bezier(&[from, a, b, p], i as f32 / n as f32))));
            }
            Seg::Close => {}
        }
    }
    for c in &mut contours {
        c.dedup_by(|a, b| (*a - *b).length() < 1e-5);
        while c.len() > 1 && (c[0] - c[c.len() - 1]).length() < 1e-5 {
            c.pop();
        }
    }
    contours.retain(|c| c.len() > 2);
    // Holes wind the other way, so one overall sign makes every normal point out of the ink.
    let total: f32 = contours.iter().map(|c| orientation(c)).sum();

    let mut out = GlyphMesh { points: vec![], triangles: vec![], contours: vec![] };
    let mut path = lyon::path::Path::builder();
    for c in &contours {
        let start = out.points.len() as u32;
        out.points.extend(c.iter().copied().zip(normals(c, total)));
        out.contours.push(start..out.points.len() as u32);
        let mut pts = c.iter().map(|p| lyon::math::point(p.x, p.y));
        if let Some(first) = pts.next() {
            path.begin(first);
            pts.for_each(|p| {
                path.line_to(p);
            });
            path.end(true);
        }
    }
    let path = path.build();
    // Endpoint ids count up through the path in the order points were added.
    let mut ids: Vec<u32> = Vec::new();
    let mut count = 0;
    for e in path.id_iter() {
        use lyon::path::Event;
        let id = match e {
            Event::Begin { at } => at,
            Event::Line { to, .. } => to,
            _ => continue,
        };
        let i = id.to_usize();
        ids.resize(ids.len().max(i + 1), u32::MAX);
        ids[i] = count;
        count += 1;
    }
    let mut buffers: lyon::VertexBuffers<(Vec2, Option<u32>), u32> = lyon::VertexBuffers::new();
    let made = lyon::FillTessellator::new().tessellate_with_ids(
        path.id_iter(),
        &path,
        None,
        &lyon::FillOptions::non_zero().with_tolerance(tolerance),
        &mut lyon::BuffersBuilder::new(&mut buffers, |v: lyon::FillVertex| {
            let at = v.position();
            (vec2(at.x, at.y), v.as_endpoint_id().map(|e| ids[e.to_usize()]))
        }),
    );
    if made.is_ok() {
        let map: Vec<u32> = buffers
            .vertices
            .iter()
            .map(|(p, id)| {
                id.unwrap_or_else(|| {
                    out.points.push((*p, Vec2::ZERO));
                    out.points.len() as u32 - 1
                })
            })
            .collect();
        out.triangles = buffers.indices.iter().map(|i| map[*i as usize]).collect();
    }
    out
}

/// Paints a glyph centred in a box, for buttons.
pub fn icon(painter: &mut Painter, ch: char, center: Pos2, em: f32, pixel: f32, color: Color32, mesh: &mut Mesh) {
    let Some(b) = glyph(Face::Music, ch).bounds else { return };
    let mid = pos2((b.min.x + b.max.x) / 2.0, (b.min.y + b.max.y) / 2.0);
    painter.glyph(Face::Music, ch, center - mid.to_vec2() * em, vec2(em, em), pixel, color, mesh);
}
