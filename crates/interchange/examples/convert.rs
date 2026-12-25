//! Reads a score and writes it back as MusicXML, printing what was lost.
//!
//! `cargo run --example convert -- in.mxl out.musicxml`; `demo` as input uses the demonstration score.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (from, to) = args.next().zip(args.next()).ok_or("usage: convert IN OUT")?;
    let score = if from == "demo" {
        score::demo()
    } else {
        let import = interchange::from_musicxml(&std::fs::read(from)?)?;
        import.lost.iter().for_each(|l| println!("{l}"));
        import.score
    };
    // Whatever can be imported must also survive being saved.
    let again = score::from_json(&score::to_json(&score))?;
    assert!(again == score, "saving changed the score");
    std::fs::write(to, interchange::to_musicxml(&score))?;
    Ok(())
}
