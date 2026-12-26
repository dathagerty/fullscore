//! How the score and each part are laid out on paper.

use crate::*;
use serde::{Deserialize, Serialize};

/// Paper for the full score or one part.
#[derive(Clone, Copy, PartialEq, Debug, Default, Serialize, Deserialize)]
pub struct Pages {
    /// A4 or A3, whichever is large enough, if not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<PaperSize>,
    #[serde(default, skip_serializing_if = "crate::model::is_default")]
    pub landscape: bool,
    /// The height of a staff in millimetres. If not given, as large as is usual and fits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub staff: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PaperSize {
    A4,
    A3,
    B4,
    Letter,
    Tabloid,
    /// Nine inches by twelve, common for printed parts.
    NineByTwelve,
    /// Ten inches by thirteen, common for parts from hire libraries.
    TenByThirteen,
}

/// What comes after a measure on paper, whatever room there is.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Turn {
    Line,
    Page,
}

impl PaperSize {
    pub const ALL: [PaperSize; 7] = [
        PaperSize::A4, PaperSize::A3, PaperSize::B4, PaperSize::Letter, PaperSize::Tabloid, PaperSize::NineByTwelve, PaperSize::TenByThirteen,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PaperSize::A4 => "A4",
            PaperSize::A3 => "A3",
            PaperSize::B4 => "B4",
            PaperSize::Letter => "Letter",
            PaperSize::Tabloid => "Tabloid",
            PaperSize::NineByTwelve => "9 × 12 in",
            PaperSize::TenByThirteen => "10 × 13 in",
        }
    }

    /// Width and height in millimetres, upright.
    pub fn size(self) -> (f32, f32) {
        match self {
            PaperSize::A4 => (210.0, 297.0),
            PaperSize::A3 => (297.0, 420.0),
            PaperSize::B4 => (250.0, 353.0),
            PaperSize::Letter => (215.9, 279.4),
            PaperSize::Tabloid => (279.4, 431.8),
            PaperSize::NineByTwelve => (228.6, 304.8),
            PaperSize::TenByThirteen => (254.0, 330.2),
        }
    }
}

impl Pages {
    pub const SMALLEST: f32 = 2.0;
    pub const LARGEST: f32 = 12.0;
    /// Staves that can be read on A4 without turning to A3.
    const MANY: usize = 14;

    /// Width and height in millimetres for so many staves.
    pub fn size(&self, staves: usize) -> (f32, f32) {
        let paper = self.paper.unwrap_or(if staves > Self::MANY { PaperSize::A3 } else { PaperSize::A4 });
        let (w, h) = paper.size();
        if self.landscape { (h, w) } else { (w, h) }
    }

    pub(crate) fn check(&self) -> bool {
        self.staff.is_none_or(|s| (Self::SMALLEST..=Self::LARGEST).contains(&s))
    }
}

impl Score {
    /// How pages look for the full score, or for one part.
    pub fn pages(&self, part: Option<usize>) -> Pages {
        part.and_then(|p| self.parts.get(p)).map_or(self.style.pages, |p| p.pages)
    }

    /// What must come after a measure in the full score, or in one part.
    pub fn turn(&self, part: Option<usize>, measure: usize) -> Option<Turn> {
        match part {
            Some(p) => self.parts.get(p)?.staves.first()?.measures.get(measure)?.turn,
            None => self.measures.get(measure)?.turn,
        }
    }
}

impl Tx<'_> {
    pub fn set_pages(&mut self, part: Option<usize>, pages: Pages) {
        match part {
            Some(part) => self.apply(Op::Pages { part, pages }),
            None => {
                let style = Style { pages, ..self.score().style };
                self.set_style(style);
            }
        }
    }

    /// Starts a new line or page after a measure of the full score or of one part, or lets the music
    /// run on.
    pub fn set_turn(&mut self, part: Option<usize>, measure: usize, turn: Option<Turn>) {
        match part {
            Some(part) => self.apply(Op::Turn { part, measure, turn }),
            None => self.set_info(measure, |i| i.turn = turn),
        }
    }
}
