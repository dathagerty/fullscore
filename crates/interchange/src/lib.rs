//! MusicXML, for moving scores to and from other notation programs.

mod read;
mod write;

pub use read::{Import, ImportError, from_musicxml};
pub use write::to_musicxml;
