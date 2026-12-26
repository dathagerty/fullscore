//! Typing words under the notes. A space, a hyphen or a line ends a syllable and goes on to the next
//! note, so that a whole verse can be typed, or pasted, without looking up.

use crate::editor::{Editor, Selection};
use engrave::Elem;
use score::*;

/// Typed for the sign that joins two words on one note, which no keyboard has.
const JOINER: &str = "~";

pub struct Singing {
    pub loc: Loc,
    pub verse: u8,
    /// What is in the text field.
    pub text: String,
    /// The syllable the note has already.
    was: String,
    /// What was in the field before it last changed.
    before: String,
    /// The note is new here: the field should take the keyboard, with all its text selected.
    pub fresh: bool,
}

impl Singing {
    fn new(score: &Score, loc: Loc, verse: u8) -> Singing {
        let was = score.event(loc).and_then(|e| e.syllable(verse)).map_or(String::new(), |s| s.text.replace(ELISION, JOINER));
        Singing { loc, verse, text: was.clone(), before: was.clone(), was, fresh: true }
    }
}

/// Puts a syllable where there was another. Without any text, what follows is about the one before.
fn put(t: &mut Tx, s: &Singing, text: &str, follow: Follow) {
    let text = text.trim();
    if !text.is_empty() {
        if text != s.was || follow != Follow::Space {
            t.set_syllable(s.loc, s.verse, Some((&text.replace(JOINER, &ELISION.to_string()), follow)));
        }
        return;
    }
    if !s.was.is_empty() {
        t.set_syllable(s.loc, s.verse, None);
    }
    let mut at = s.loc;
    while follow != Follow::Space
        && let Some(before) = t.score().sung_beside(at, true)
    {
        if let Some(old) = t.score().event(before).and_then(|e| e.syllable(s.verse)).cloned() {
            t.set_syllable(before, s.verse, Some((&old.text, follow)));
            return;
        }
        at = before;
    }
}

impl Editor {
    /// The first selected note that words can go under.
    fn to_sing(&self) -> Option<Loc> {
        let s = self.score();
        let note = self.events().into_iter().find(|l| s.event(*l).is_some_and(|e| !e.is_rest()))?;
        if s.is_struck(note) { Some(note) } else { s.sung_beside(note, true) }
    }
    pub fn can_sing(&self) -> bool {
        self.to_sing().is_some()
    }

    /// Starts typing words at the selected note.
    pub fn sing(&mut self) {
        match self.to_sing() {
            Some(loc) => self.sing_at(loc, 0),
            None => self.notice = Some("Select a note to put words under".into()),
        }
    }

    /// Goes on typing at another note or verse.
    pub fn sing_at(&mut self, loc: Loc, verse: u8) {
        self.finish_syllable();
        self.stop_writing();
        self.singing = Some(Singing::new(self.score(), loc, verse));
        self.show_sung();
    }

    pub fn sing_beside(&mut self, back: bool) {
        let Some((loc, verse)) = self.singing.as_ref().map(|s| (s.loc, s.verse)) else { return };
        let next = self.score().sung_beside(loc, back).unwrap_or(loc);
        self.sing_at(next, verse);
    }

    pub fn sing_verse(&mut self, by: i8) {
        let Some((loc, verse)) = self.singing.as_ref().map(|s| (s.loc, s.verse)) else { return };
        self.sing_at(loc, verse.saturating_add_signed(by).min(MAX_VERSES - 1));
    }

    pub fn stop_singing(&mut self) {
        self.finish_syllable();
    }

    /// Keeps what was typed last, though nothing came after it.
    fn finish_syllable(&mut self) {
        let Some(s) = self.singing.take() else { return };
        if s.text.trim() != s.was {
            let follow = self.score().event(s.loc).and_then(|e| e.syllable(s.verse)).map_or(Follow::Space, |s| s.follow);
            let follow = if s.text.trim().is_empty() { Follow::Space } else { follow };
            self.edit(|t| put(t, &s, &s.text, follow));
        }
    }

    /// Takes the syllables that are complete out of the text field, and goes on by as many notes.
    pub fn typed(&mut self) {
        let Some(mut s) = self.singing.take() else { return };
        let ends = |c: char| c == '-' || c == '_' || c.is_whitespace();
        let mut typed = std::mem::take(&mut s.text);
        if s.before == s.was && typed.chars().count() == 1 && typed.contains(ends) {
            // Typed over a syllable that was there: that stays, and only what follows it changes.
            typed.insert_str(0, &s.was);
        }
        // Words copied from elsewhere often have spaces around their hyphens.
        let typed = typed.replace(" - ", "-");
        let mut rest = typed.as_str();
        let loc = s.loc;
        self.edit(|t| {
            while let Some((i, c)) = rest.char_indices().find(|(_, c)| ends(*c)) {
                let text = &rest[..i];
                rest = &rest[i + c.len_utf8()..];
                let follow = match c {
                    '-' => Follow::Hyphen,
                    '_' => Follow::Line,
                    _ => Follow::Space,
                };
                if follow == Follow::Space {
                    rest = rest.trim_start();
                }
                put(t, &s, text, follow);
                let next = t.score().sung_beside(s.loc, false);
                s = Singing::new(t.score(), next.unwrap_or(s.loc), s.verse);
                if next.is_none() {
                    rest = "";
                }
            }
        });
        if !rest.is_empty() {
            s.text = rest.into();
        } else if s.loc == loc && !s.fresh {
            s.text.clear();
        }
        s.fresh &= rest.is_empty();
        s.before = s.text.clone();
        self.singing = Some(s);
        self.show_sung();
    }

    /// After undoing, shows what the note has now.
    pub(crate) fn sing_again(&mut self) {
        if let Some(s) = self.singing.take()
            && self.score().event(s.loc).is_some_and(|e| !e.is_rest())
        {
            self.singing = Some(Singing::new(self.score(), s.loc, s.verse));
        }
    }

    /// Goes where the user has tapped, or stops if that was no note.
    pub fn sing_where_selected(&mut self) {
        let Some((loc, verse)) = self.singing.as_ref().map(|s| (s.loc, s.verse)) else { return };
        match self.selection {
            Selection::Note(e) if e.loc == loc => {}
            Selection::Note(_) if self.can_sing() => {
                let loc = self.to_sing().unwrap_or(loc);
                self.sing_at(loc, verse);
            }
            _ => self.finish_syllable(),
        }
    }

    fn show_sung(&mut self) {
        if let Some(s) = &self.singing {
            let top = self.score().event(s.loc).and_then(Event::top);
            self.cursor = s.loc;
            self.selection = Selection::Note(Elem::new(s.loc, top));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Loc = Loc { staff: StaffId { part: 0, staff: 0 }, measure: 0, voice: 0, at: Frac::ZERO };

    /// Quarter notes in two measures, but for a silent measure and a rest between, and one tied over.
    fn song() -> Editor {
        let mut doc = Document::new(Score::new("", vec![instrument("soprano").unwrap()], 3, TimeSig::new(4, 4), Key::new(0)));
        let mut at = AT;
        for _ in 0..4 {
            at = doc.edit(|t| t.enter(at, Dur::new(Base::Quarter), &[Pitch::new(Step::C, 0, 5)])).unwrap();
        }
        let mut at = Loc { measure: 2, at: Frac::new(1, 4), ..AT };
        for base in [Base::Quarter, Base::Quarter, Base::Quarter] {
            at = doc.edit(|t| t.enter(at, Dur::new(base), &[Pitch::new(Step::D, 0, 5)])).unwrap();
        }
        doc.edit(|t| t.toggle_tie(Loc { measure: 2, at: Frac::new(1, 4), ..AT }, Pitch::new(Step::D, 0, 5)));
        let mut e = Editor::new(doc.score().clone());
        e.select(Elem::new(AT, Some(Pitch::new(Step::C, 0, 5))), false);
        e.sing();
        e
    }
    /// Types as a keyboard would, over the selected text of a new note.
    fn keys(e: &mut Editor, text: &str) {
        for c in text.chars() {
            let s = e.singing.as_mut().unwrap();
            if std::mem::take(&mut s.fresh) {
                s.text.clear();
            }
            s.text.push(c);
            e.typed();
        }
    }
    fn sung(e: &Editor, verse: u8) -> String {
        let s = e.score();
        let events = (0..3).flat_map(|m| s.voice(AT.staff, m, 0)).filter(|e| !e.is_rest());
        let show = |s: &Syllable| format!("{}{}", s.text, [" ", "-", "_"][s.follow as usize]);
        events.map(|e| e.syllable(verse).map_or(".".into(), show)).collect::<Vec<_>>().join("|")
    }

    #[test]
    fn words_go_on_from_note_to_note_past_rests_and_ties() {
        let mut e = song();
        keys(&mut e, "Glo-ri-a in ex-cel");
        e.stop_singing();
        assert_eq!(sung(&e, 0), "Glo-|ri-|a |in |ex-|.|cel ");
        assert!(e.singing.is_none());
    }

    #[test]
    fn a_verse_can_be_pasted_and_undone_at_once() {
        let mut e = song();
        e.sing_verse(1);
        e.singing.as_mut().unwrap().text = "Glo - ri - a  in\nex-".into();
        e.typed();
        assert_eq!((sung(&e, 0), sung(&e, 1)), (".|.|.|.|.|.|.".into(), "Glo-|ri-|a |in |ex-|.|.".into()));
        e.undo();
        assert_eq!(sung(&e, 1), ".|.|.|.|.|.|.");
    }

    #[test]
    fn a_word_is_held_under_notes_passed_over() {
        let mut e = song();
        keys(&mut e, "A__men ");
        assert_eq!(sung(&e, 0), "A_|.|men |.|.|.|.");
        // Said later, with a space typed first.
        keys(&mut e, "-");
        assert_eq!(sung(&e, 0), "A_|.|men-|.|.|.|.");
    }

    #[test]
    fn passing_over_words_keeps_them_and_typing_replaces_them() {
        let mut e = song();
        keys(&mut e, "Ky-ri-e~e lei-son ");
        let all = sung(&e, 0);
        assert_eq!(all, "Ky-|ri-|e‿e |lei-|son |.|.");
        e.sing_at(AT, 0);
        keys(&mut e, "     ");
        assert_eq!(sung(&e, 0), all);
        e.sing_at(AT, 0);
        keys(&mut e, "Chri-ste ");
        assert_eq!(sung(&e, 0), "Chri-|ste |e‿e |lei-|son |.|.");
        // Emptied, a note loses its syllable.
        e.sing_at(AT, 0);
        e.singing.as_mut().unwrap().text.clear();
        e.typed();
        e.sing_beside(false);
        assert_eq!(sung(&e, 0), ".|ste |e‿e |lei-|son |.|.");
        // What follows can be changed without typing the word again.
        keys(&mut e, "_");
        assert_eq!(sung(&e, 0), ".|ste_|e‿e |lei-|son |.|.");
    }

    #[test]
    fn tapping_elsewhere_moves_the_words_or_ends_them() {
        let mut e = song();
        let s = e.singing.as_mut().unwrap();
        s.text = "la".into();
        e.typed();
        let third = Loc { at: Frac::new(1, 2), ..AT };
        e.select(Elem::new(third, Some(Pitch::new(Step::C, 0, 5))), false);
        e.sing_where_selected();
        assert_eq!((sung(&e, 0).as_str(), e.singing.as_ref().map(|s| s.loc)), ("la |.|.|.|.|.|.", Some(third)));
        e.selection = Selection::None;
        e.sing_where_selected();
        assert!(e.singing.is_none());
    }
}
