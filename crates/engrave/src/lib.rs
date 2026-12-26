//! Music engraving.
//!
//! [`Engraver::layout`] turns a [`Document`](score::Document) into a [`Layout`]: measures are
//! engraved independently, cached by revision, then flowed into systems. A `Layout` answers
//! geometric questions (what is under this finger?) and draws any region of itself as a
//! [`Scene`] of plain shapes, which a renderer needs no musical knowledge to paint.
//!
//! The unit everywhere is the staff space, a quarter of a staff's height. `y` grows downwards.

mod draw;
mod font;
mod layout;
mod marks;
mod measure;
mod pdf;
mod scene;
mod smufl;

pub use draw::{Ghost, ghost};
pub use font::{Face, Glyph, Seg, glyph, text_width};
pub use layout::{Engraver, Flow, Layout, Place, View, slots};
pub use marks::bezier;
pub use pdf::{Sheets, pdf, pdf_of_all};
pub use smufl::{PED as PEDAL_GLYPH, accidental as accidental_glyph, dynamic as dynamic_glyph, head as head_glyph, finger as finger_glyph, ornament as ornament_glyph, string as string_glyph};
pub use scene::{Elem, Item, Pt, Rect, Scene, Shape, lens, across, pt};
