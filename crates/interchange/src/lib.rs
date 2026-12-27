//! MusicXML, for moving scores to and from other notation programs, and MIDI to and from sequencers.

mod chords;
mod cues;
mod kits;
mod midi;
mod midi_in;
mod read;
mod signs;
mod write;

pub use midi::to_midi;
pub use midi_in::{from_midi, is_midi};
pub use read::{Import, ImportError, from_musicxml};
pub use write::to_musicxml;

/// Packs files into one, as they are.
pub fn zip(files: Vec<(String, Vec<u8>)>) -> std::io::Result<Vec<u8>> {
    use std::io::Write;
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    let plain = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for (name, bytes) in files {
        out.start_file(name, plain)?;
        out.write_all(&bytes)?;
    }
    Ok(out.finish()?.into_inner())
}
