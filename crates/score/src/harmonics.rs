//! Artificial harmonics: strings stopped with one finger and touched with another, which is written
//! as a diamond over the stopped note.

use crate::*;

/// By how much more the stopped note sounds, in semitones, when the string is touched so many above it.
fn up(touched: i32) -> Option<i32> {
    match touched {
        3 => Some(31),
        4 | 9 => Some(28),
        5 => Some(24),
        7 => Some(19),
        12 => Some(12),
        _ => None,
    }
}

/// Which notes of a chord, lowest first, are the stopped and the touched one of a harmonic.
pub(crate) fn harmonics(notes: &[Note]) -> impl Iterator<Item = (Pitch, Pitch, i32)> + '_ {
    notes.windows(2).filter_map(|w| {
        let pair = w[0].head != Head::Diamond && w[1].head == Head::Diamond;
        let by = up(w[1].pitch.midi() - w[0].pitch.midi()).filter(|_| pair)?;
        Some((w[0].pitch, w[1].pitch, by))
    })
}

impl Instrument {
    /// Whether players touch strings with one finger while another stops them.
    pub fn has_harmonics(&self) -> bool {
        self.family == Family::Strings && !self.is_kit()
    }

    /// How many semitones over what is written a note among others sounds, or `None` if it isn't heard
    /// itself, but only touched.
    pub fn harmonic(&self, notes: &[Note], p: Pitch) -> Option<i32> {
        if !self.has_harmonics() {
            return Some(0);
        }
        for (stopped, touched, by) in harmonics(notes) {
            match p {
                _ if p == touched => return None,
                _ if p == stopped => return Some(by),
                _ => {}
            }
        }
        Some(0)
    }

    /// The note that is heard when this one is played, and by how much higher it sounds: of a harmonic
    /// the stopped one, whichever of the two is meant.
    pub fn heard(&self, notes: &[Note], p: Pitch) -> (Pitch, i32) {
        let of = harmonics(notes).filter(|_| self.has_harmonics()).find(|h| p == h.0 || p == h.1);
        of.map_or((p, 0), |h| (h.0, h.2))
    }
}

impl Tx<'_> {
    /// Makes a single note an artificial harmonic, touched a fourth above, or an ordinary one again.
    /// What it is tied to goes along. Returns whether that can be.
    pub fn set_harmonic(&mut self, loc: Loc, on: bool) -> bool {
        let mut at = Some(loc);
        let mut done = false;
        while let Some(here) = at {
            let Some(e) = self.score().event(here) else { break };
            let goes_on = e.notes.first().is_some_and(|n| n.tie);
            let touched: Vec<Pitch> = harmonics(&e.notes).map(|h| h.1).collect();
            if on {
                let [n] = e.notes[..] else { break };
                let fourth = n.pitch.transpose(Interval::new(3, 5));
                if !fourth.is_valid() || !e.alternate.is_empty() || n.head == Head::Diamond {
                    break;
                }
                self.modify(here, |e| {
                    e.artics.retain(|a| *a != Articulation::Harmonic);
                    e.notes.push(Note { tie: n.tie, head: Head::Diamond, ..Note::new(fourth) });
                });
            } else if touched.is_empty() {
                break;
            } else {
                self.modify(here, |e| e.notes.retain(|n| !touched.contains(&n.pitch)));
            }
            done = true;
            at = self.score().next_event(here).map(|n| n.0).filter(|_| goes_on);
        }
        done
    }

    /// Gives a note another head.
    pub fn set_head(&mut self, loc: Loc, grace: Option<GraceId>, pitch: Pitch, head: Head) -> bool {
        self.modify(loc, |e| e.notes_at(grace, pitch).for_each(|n| n.head = head))
    }
}
