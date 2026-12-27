//! Reads a score, from MusicXML or MIDI, and writes it back as MusicXML, or as MIDI if that is what `OUT` ends in,
//! printing what was lost.
//!
//! `cargo run --example convert -- in.mxl out.musicxml`; `demo` as input uses the demonstration score.

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (from, to) = args.next().zip(args.next()).ok_or("usage: convert IN OUT")?;
    let score = if from == "demo" {
        score::demo()
    } else {
        let bytes = std::fs::read(from)?;
        let import = if interchange::is_midi(&bytes) { interchange::from_midi(&bytes)? } else { interchange::from_musicxml(&bytes)? };
        import.lost.iter().for_each(|l| println!("{l}"));
        import.score
    };
    // Whatever can be imported must also survive being saved.
    let again = score::from_json(&score::to_json(&score))?;
    assert!(again == score, "saving changed the score");
    let out = if to.ends_with(".mid") { interchange::to_midi(&score) } else { interchange::to_musicxml(&score).into_bytes() };
    std::fs::write(to, out)?;
    Ok(())
}
