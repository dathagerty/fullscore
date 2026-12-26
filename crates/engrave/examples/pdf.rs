//! Writes the demo score, and one part from it, as PDF: `cargo run --example pdf -- out-dir`

use engrave::{Engraver, Flow, Sheets, View, pdf};
use score::{Document, demo};
use std::path::PathBuf;

fn main() -> std::io::Result<()> {
    let dir = PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    let doc = Document::new(demo());
    let start = std::time::Instant::now();
    // The score on A3 with 1.1 mm spaces; a player's part on A4 with 1.75 mm.
    let jobs = [("score", View::full(doc.score(), false), 297.0, 420.0, 1.1), ("clarinet", View { parts: vec![5], concert: false }, 210.0, 297.0, 1.75)];
    for (name, view, w, h, mm) in jobs {
        let flow = Flow::Pages { width: w / mm, height: h / mm, margin: 14.0 / mm };
        let layout = Engraver::default().layout(&doc, &view, flow);
        std::fs::write(dir.join(format!("{name}.pdf")), pdf(&Sheets { name: name.into(), layout, space_mm: mm }, doc.score()))?;
    }
    println!("{:?}", start.elapsed());
    Ok(())
}
