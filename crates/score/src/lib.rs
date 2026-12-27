//! The score model.
//!
//! A [`Score`] is a list of measures (time, key, tempo) shared by every part, and a list of
//! [`Part`]s holding the notes. Pitches are always stored **sounding**; transposing instruments
//! are transposed when they are displayed. A part extracted for a player is a view of the same
//! data, never a copy, so score and parts cannot drift apart.
//!
//! Unpitched percussion uses the same notes, but there a pitch says only where on the staff the note
//! is written. The instrument's [`kit`](Instrument::kit) says what sounds there.
//!
//! All mutation goes through [`Document::edit`], which records inverse operations for undo and
//! bumps a revision per touched measure so that layout can be incremental.

mod again;
mod arrange;
mod beams;
mod chord;
mod condense;
mod cross;
mod cue;
mod demo;
mod divisi;
mod document;
mod drums;
mod edit;
mod ensemble;
mod excerpt;
mod file;
mod finger;
mod frac;
mod harmonics;
mod heading;
mod instrument;
mod model;
mod octave;
mod pages;
mod pitch;
mod range;
mod rhythm;
mod route;
mod signs;
mod stretch;
mod take;
mod tempo;
mod time;

pub use again::{Again, REPEATED};
pub use beams::{BeamRun, Beamed, beam_runs, goes_up, stem_goes_up};
pub use chord::{Harmony, Tone};
pub use condense::{Condensed, Shared, Sharing};
pub use cross::{shared_rests, FARTHEST, Shown, Sides};
pub use cue::Cue;
pub use demo::demo;
pub use divisi::MOST_STAVES;
pub use document::{Document, Op, Tx};
pub use drums::{Drum, Head, MOST_DRUMS, ORCHESTRAL, Sound, sounds};
pub use edit::Clip;
pub use ensemble::{Ensemble, ensembles, ensembles_from_json, ensembles_to_json, number, orchestra, place};
pub use excerpt::Excerpt;
pub use file::{FileError, Glance, from_json, glance, to_json};
pub use finger::Finger;
pub use frac::Frac;
pub use heading::{Heading, HeadingId, MovedHeading};
pub use instrument::{Clef, Family, Instrument, catalog, instrument};
pub use model::*;
pub use octave::{OCTAVES, in_octaves, octave_name};
pub use pages::{Pages, PaperSize, Turn};
pub use pitch::{Interval, Key, Pitch, Step};
pub use range::Playable;
pub use signs::{Eyes, ReadNote, Reminder, Side};
pub use take::{Struck, voices};
pub use tempo::{Gradual, Pace, PaceWords, TempoChange, pace_words};
pub use rhythm::{Base, Dur, Tuplet, decompose, tuplet_groups};
pub use time::{Groups, TimeLook, TimeSig};
