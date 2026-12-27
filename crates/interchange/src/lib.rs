//! MusicXML, for moving scores to and from other notation programs, MIDI to and from sequencers, and
//! files of MuseScore's.

mod chords;
mod cues;
mod homes;
mod kits;
mod midi;
mod midi_in;
mod midi_said;
mod musescore;
mod read;
mod signs;
mod write;

pub use midi::to_midi;
pub use midi_in::{from_midi, is_midi};
pub use musescore::{from_musescore, is_musescore};
pub use read::{Import, ImportError, from_musicxml};
pub use write::to_musicxml;

/// Reads a score of any format there is a reader for, going by what is in it.
pub fn read(bytes: &[u8]) -> Result<Import, ImportError> {
    if is_midi(bytes) {
        from_midi(bytes)
    } else if is_musescore(bytes) {
        from_musescore(bytes)
    } else {
        from_musicxml(bytes)
    }
}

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
