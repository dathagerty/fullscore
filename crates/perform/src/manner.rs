use crate::Unfolded;
use score::*;

/// How notes are produced, where that calls for a different sound.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Manner {
    /// One player, in the ordinary way.
    #[default]
    Solo,
    /// Many strings together, bowed.
    Section,
    /// The bow moving as fast as possible.
    Tremolo,
    Pizzicato,
}

/// What changes the colour of the sound, whatever the manner.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Colour {
    #[default]
    Plain,
    /// Strings or brass with a mute. For horns, the hand will do.
    Muted,
    /// Bowed over the fingerboard: sul tasto.
    Fingerboard,
    /// Bowed at the bridge: sul ponticello.
    Bridge,
}

/// Whether string parts are for sections rather than single players: they are when there are
/// basses, which small groups seldom have.
pub fn has_sections(score: &Score) -> bool {
    score.parts.iter().any(|p| p.instrument.id == "double-bass")
}

#[derive(Clone, Copy, Default)]
struct State {
    plucked: bool,
    muted: bool,
    /// Where strings are bowed.
    place: Colour,
    solo: bool,
    /// Short bow strokes until told otherwise.
    short: bool,
}

/// What a staff has been told, in order of time.
pub struct Manners {
    sections: bool,
    states: Vec<(Frac, State)>,
}

impl Manners {
    pub fn new(unfolded: &Unfolded, staff: StaffId, sections: bool) -> Manners {
        Manners::read(&unfolded.score, staff, sections, |m| unfolded.back_to(m))
    }

    /// `back_to` says where a measure was played before, if there was just a jump back to it.
    pub fn read(score: &Score, staff: StaffId, sections: bool, back_to: impl Fn(usize) -> Option<usize>) -> Manners {
        let mut state = State::default();
        let mut states = vec![(Frac::ZERO, state)];
        let mut start = Frac::ZERO;
        let mut entering: Vec<State> = Vec::with_capacity(score.measures.len());
        for (m, info) in score.measures.iter().enumerate() {
            // Going back, players do as they did there the first time.
            if let Some(before) = back_to(m) {
                state = entering[before];
                states.push((start, state));
            }
            entering.push(state);
            for d in &score.staff_measure(score.read_by(staff, m), m).directions {
                if let DirectionKind::Technique(text) = &d.kind {
                    state.hear(text);
                    states.push((start + d.at, state));
                }
            }
            start += info.len();
        }
        Manners { sections, states }
    }

    fn state(&self, at: Frac) -> State {
        self.states[self.states.partition_point(|s| s.0 <= at).max(1) - 1].1
    }

    /// How a member of a family plays then.
    pub fn at(&self, at: Frac, family: Family) -> Manner {
        let s = self.state(at);
        match family {
            Family::Strings if s.plucked => Manner::Pizzicato,
            Family::Strings if self.sections && !s.solo => Manner::Section,
            _ => Manner::Solo,
        }
    }

    /// The colour of what it plays then.
    pub fn colour(&self, at: Frac, family: Family) -> Colour {
        let s = self.state(at);
        match family {
            Family::Strings | Family::Brass if s.muted => Colour::Muted,
            // Plucking has its own place.
            Family::Strings if !s.plucked => s.place,
            _ => Colour::Plain,
        }
    }

    /// How one note is played then, and its colour: a sign over it counts for more than words.
    pub fn of(&self, e: &Event, at: Frac, family: Family) -> (Manner, Colour) {
        let has = |a| e.artics.contains(&a);
        let (manner, colour) = (self.at(at, family), self.colour(at, family));
        match family {
            Family::Strings if has(Articulation::Stopped) || has(Articulation::Snap) => (Manner::Pizzicato, if colour == Colour::Muted { colour } else { Colour::Plain }),
            Family::Brass if has(Articulation::Stopped) => (manner, Colour::Muted),
            Family::Brass if has(Articulation::Open) => (manner, Colour::Plain),
            _ => (manner, colour),
        }
    }

    pub fn short(&self, at: Frac) -> bool {
        self.state(at).short
    }
}

impl State {
    /// Takes in an instruction such as "pizz." or "senza sord., arco".
    fn hear(&mut self, text: &str) {
        let text = text.to_lowercase();
        let mut without = false;
        for w in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
            let is = |ways: &[&str]| ways.iter().any(|x| w.starts_with(x));
            if is(&["pizz"]) {
                self.plucked = true;
            } else if w == "arco" {
                (self.plucked, self.short) = (false, false);
            } else if is(&["sord", "mute"]) {
                self.muted = !without;
            } else if is(&["stopped", "gestopft", "chiuso", "bouch"]) {
                self.muted = true;
            } else if is(&["pont", "steg", "bridge"]) {
                self.place = Colour::Bridge;
            } else if is(&["tast", "griffbrett", "fingerboard", "flautand"]) {
                self.place = Colour::Fingerboard;
            } else if matches!(w, "off" | "open" | "aperto" | "ouvert" | "offen") {
                self.muted = false;
            } else if is(&["solo"]) {
                self.solo = true;
            } else if matches!(w, "tutti" | "section") {
                self.solo = false;
            } else if is(&["spicc", "stacc", "saltando"]) {
                self.short = true;
            } else if matches!(w, "ord" | "ordinario" | "legato" | "nat" | "naturale") {
                (self.short, self.place) = (false, Colour::Plain);
            }
            without = matches!(w, "senza" | "sans" | "ohne" | "without" | "no");
        }
    }
}
