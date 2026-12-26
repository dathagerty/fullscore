//! Lines that say to play in another octave than what is written. Pitches stay as they sound, so a
//! line changes only where the notes stand on the staff.

use crate::*;

/// How many octaves higher a line can say to play, from the most usual.
pub const OCTAVES: [i8; 4] = [1, -1, 2, -2];

/// What a line that says so many octaves higher is called.
pub fn octave_name(octaves: i8) -> &'static str {
    match octaves {
        3.. => "22ma",
        2 => "15ma",
        0..2 => "8va",
        -1 => "8vb",
        -2 => "15mb",
        _ => "22mb",
    }
}

impl Score {
    /// Octave lines in a measure: from when until when in it, and how many octaves higher than
    /// written the notes sound.
    pub fn octaves(&self, staff: StaffId, measure: usize) -> Vec<(Frac, Frac, i8)> {
        let mut out = Vec::new();
        if self.parts[staff.part].at(measure).is_kit() {
            return out;
        }
        for (m, here) in self.parts[staff.part].staves[staff.staff].measures[..=measure].iter().enumerate() {
            for d in &here.directions {
                let DirectionKind::Octave { octaves, len } = d.kind else { continue };
                // From its start to the barline before this measure.
                let before = self.between((m, d.at), (measure, Frac::ZERO));
                if len > before {
                    out.push(((Frac::ZERO - before).max(Frac::ZERO), (len - before).min(self.measures[measure].len()), octaves));
                }
            }
        }
        out
    }

    /// How many octaves higher than written a note at a moment sounds.
    pub fn octave_on(&self, staff: StaffId, measure: usize, at: Frac) -> i8 {
        in_octaves(&self.octaves(staff, measure), at)
    }
}

/// The octaves at a moment, given those of its measure.
pub fn in_octaves(lines: &[(Frac, Frac, i8)], at: Frac) -> i8 {
    lines.iter().find(|l| l.0 <= at && at < l.1).map_or(0, |l| l.2)
}
