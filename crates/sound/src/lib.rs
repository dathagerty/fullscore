//! Makes performances heard: reads SoundFont 2 and 3 files, plays their samples, and puts the
//! players on a stage. Knows nothing of notation, and leaves reaching the loudspeakers to others.

mod bank;
mod colour;
mod file;
mod hall;
mod player;
mod stage;
mod voice;

pub use bank::{Bank, BankError, Patch};
pub use file::{Encoder, Format};
pub use player::{Need, Player};
pub use voice::single;
