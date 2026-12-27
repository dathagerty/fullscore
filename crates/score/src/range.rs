//! How high and low instruments can play.

use crate::{Event, Articulation, Instrument, Pitch};

/// How a note lies for an instrument.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Playable {
    Usual,
    /// Only for some players, or on some instruments, such as a double bass with five strings.
    Extreme,
    Beyond,
}

/// Sounding MIDI keys by instrument: the lowest and highest usual, and the lowest and highest there
/// are. Those left out, such as organs, depend on what is at hand.
const RANGES: &[(&str, [i32; 2], [i32; 2])] = &[
    ("piccolo", [74, 105], [72, 108]),
    ("flute", [60, 96], [59, 101]),
    ("alto-flute", [55, 86], [54, 91]),
    ("bass-flute", [48, 79], [47, 84]),
    ("soprano-recorder", [72, 96], [72, 100]),
    ("alto-recorder", [65, 89], [65, 93]),
    ("tenor-recorder", [60, 84], [60, 88]),
    ("bass-recorder", [53, 77], [53, 81]),
    ("oboe", [58, 88], [58, 93]),
    ("oboe-damore", [56, 83], [56, 87]),
    ("english-horn", [52, 81], [51, 84]),
    ("clarinet-eb", [55, 94], [55, 99]),
    ("clarinet-bb", [50, 89], [50, 94]),
    ("clarinet-a", [49, 88], [49, 93]),
    ("basset-horn", [41, 79], [41, 84]),
    ("alto-clarinet", [42, 77], [42, 82]),
    ("bass-clarinet", [37, 72], [34, 79]),
    ("contrabass-clarinet", [25, 60], [22, 65]),
    ("soprano-sax", [56, 88], [56, 95]),
    ("alto-sax", [49, 81], [49, 90]),
    ("tenor-sax", [44, 76], [44, 84]),
    ("baritone-sax", [36, 69], [36, 77]),
    ("bassoon", [34, 72], [33, 77]),
    ("contrabassoon", [22, 55], [21, 60]),
    ("horn-f", [41, 77], [34, 81]),
    ("trumpet-bb", [52, 82], [52, 89]),
    ("trumpet-c", [54, 84], [54, 90]),
    ("piccolo-trumpet", [62, 87], [59, 93]),
    ("cornet-eb", [57, 87], [57, 92]),
    ("cornet", [52, 82], [52, 87]),
    ("flugelhorn", [52, 79], [47, 84]),
    ("tenor-horn", [45, 75], [45, 80]),
    ("baritone-horn", [40, 70], [40, 75]),
    ("alto-trombone", [45, 75], [45, 79]),
    ("trombone", [40, 72], [28, 77]),
    ("trombone-tc", [40, 72], [28, 77]),
    ("bass-trombone", [34, 67], [22, 72]),
    ("euphonium", [34, 70], [28, 77]),
    ("euphonium-tc", [34, 70], [28, 77]),
    ("tuba", [26, 65], [21, 70]),
    ("bass-eb", [33, 63], [24, 70]),
    ("bass-bb", [28, 58], [22, 65]),
    ("timpani", [38, 57], [35, 62]),
    ("glockenspiel", [79, 108], [77, 112]),
    ("xylophone", [65, 108], [60, 108]),
    ("vibraphone", [53, 89], [48, 96]),
    ("marimba", [45, 96], [36, 96]),
    ("tubular-bells", [60, 77], [53, 79]),
    ("harp", [23, 104], [23, 104]),
    ("celesta", [60, 108], [48, 108]),
    ("piano", [21, 108], [21, 108]),
    ("harpsichord", [29, 89], [29, 91]),
    ("guitar", [40, 83], [38, 88]),
    ("jazz-guitar", [40, 86], [35, 88]),
    ("electric-guitar", [40, 86], [35, 88]),
    ("jazz-bass", [28, 67], [23, 72]),
    ("bass-guitar", [28, 67], [23, 72]),
    ("soprano", [60, 81], [57, 86]),
    ("mezzo-soprano", [57, 77], [53, 82]),
    ("alto", [55, 74], [50, 79]),
    ("tenor", [48, 69], [43, 74]),
    ("baritone", [45, 65], [40, 69]),
    ("bass", [41, 62], [35, 67]),
    ("violin", [55, 100], [55, 108]),
    ("viola", [48, 88], [48, 100]),
    ("cello", [36, 81], [36, 96]),
    ("double-bass", [28, 60], [23, 72]),
];

impl Instrument {
    /// How a sounding pitch lies. Unknown instruments can play anything.
    pub fn reach(&self, p: Pitch) -> Playable {
        let Some((_, usual, all)) = RANGES.iter().find(|r| r.0 == self.id).filter(|_| !self.is_kit()) else { return Playable::Usual };
        let key = p.midi();
        let within = |r: &[i32; 2]| (r[0]..=r[1]).contains(&key);
        match () {
            _ if within(usual) => Playable::Usual,
            _ if within(all) => Playable::Extreme,
            _ => Playable::Beyond,
        }
    }

    /// How a note of an event lies. Harmonics go higher than anything else, and a string can be touched
    /// anywhere.
    pub fn reaches(&self, e: &Event, p: Pitch) -> Playable {
        let high = || RANGES.iter().any(|r| r.0 == self.id && p.midi() > r.1[1]);
        if e.artics.contains(&Articulation::Harmonic) && high() || self.harmonic(&e.notes, p).is_none() { Playable::Usual } else { self.reach(p) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_of_instruments_there_are() {
        for (id, usual, all) in RANGES {
            assert!(crate::instrument(id).is_some(), "{id}");
            assert!(all[0] <= usual[0] && usual[0] < usual[1] && usual[1] <= all[1], "{id}");
        }
    }
}
