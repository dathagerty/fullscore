//! The list of a score's instruments, to add to, reorder and rename, and the user's own ensembles.

use crate::app::{Named, field};
use crate::theme::{self, TOUCH};
use eframe::egui::{Align, Button, Layout as Flow, RichText, ScrollArea, Ui, vec2};
use score::*;

/// More than anybody writes for, and as many as stay quick to edit.
const MAX_PARTS: usize = 100;

pub enum Change {
    Add(Instrument),
    Remove(usize),
    Move(usize, usize),
    Rename(usize, String, String),
}

/// What part of the list is being worked on.
#[derive(Default)]
pub enum Players {
    #[default]
    List,
    /// Choosing instruments to add, among those that match some words.
    Adding(String),
    Renaming { at: usize, name: String, short: String },
    /// Naming an ensemble made of the instruments here.
    Saving(String),
}

/// What came of showing the list.
#[derive(Default)]
pub struct Outcome {
    pub change: Option<Change>,
    pub save: Option<String>,
    pub done: bool,
}

impl Players {
    pub fn title(&self) -> &'static str {
        match self {
            Players::List => "Instruments",
            Players::Adding(_) => "Add instruments",
            Players::Renaming { .. } => "Rename instrument",
            Players::Saving(_) => "Save as an ensemble",
        }
    }

    pub fn show(&mut self, ui: &mut Ui, players: &[Instrument]) -> Outcome {
        let mut out = Outcome::default();
        let height = ui.ctx().content_rect().height() * 0.5;
        let list = |id: &str| ScrollArea::vertical().id_salt(id).max_height(height).auto_shrink([false, true]);
        let mut next = None;
        match self {
            Players::List => {
                list("players").show(ui, |ui| {
                    for (i, player) in players.iter().enumerate() {
                        let r = line(ui, i, player, players.len(), &mut out.change);
                        if r {
                            next = Some(Players::Renaming { at: i, name: player.name.clone(), short: player.short.clone() });
                        }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(players.len() < MAX_PARTS, Button::new("Add…")).clicked() {
                        next = Some(Players::Adding(String::new()));
                    }
                    if ui.button("Save as an ensemble…").clicked() {
                        next = Some(Players::Saving(String::new()));
                    }
                    out.done = ui.button("Done").clicked();
                });
            }
            Players::Adding(wanted) => {
                field(ui, "Search", wanted);
                let wanted = &*wanted;
                let fits = |i: &Instrument| is_like(&i.name, wanted);
                // As tall whatever is found, or the search box would move while typing.
                list("catalog").auto_shrink(false).show(ui, |ui| {
                    let mut any = false;
                    for f in Family::ALL {
                        let found: Vec<Instrument> = catalog().filter(|i| i.family == f && fits(i)).collect();
                        if !found.is_empty() {
                            ui.label(RichText::new(f.name()).small().color(theme::FAINT));
                            any = true;
                        }
                        for i in found {
                            let have = players.iter().filter(|p| p.id == i.id).count();
                            let count = if have == 0 { String::new() } else { have.to_string() };
                            let add = Button::new(&i.name).right_text(RichText::new(count).color(theme::ACCENT)).min_size(vec2(ui.available_width(), 0.0));
                            if ui.add_enabled(players.len() < MAX_PARTS, add).clicked() {
                                out.change = Some(Change::Add(i));
                            }
                        }
                    }
                    if !any {
                        ui.label("No instrument has that name. Add one like it, and rename it.");
                    }
                });
                ui.add_space(8.0);
                if ui.button("Back").clicked() {
                    next = Some(Players::List);
                }
            }
            Players::Renaming { at, name, short } => {
                field(ui, "Name, before the first system", name);
                field(ui, "Short name, before the others", short);
                if let Some(ok) = crate::app::confirm(ui, "Rename") {
                    if ok && !name.trim().is_empty() {
                        out.change = Some(Change::Rename(*at, name.trim().into(), short.trim().into()));
                    }
                    next = Some(Players::List);
                }
            }
            Players::Saving(name) => {
                field(ui, "Name", name);
                ui.label(RichText::new("It joins the ensembles to choose from when you start a score on this device. One of yours with the same name is replaced.").small().color(theme::FAINT));
                if let Some(ok) = crate::app::confirm(ui, "Save") {
                    if ok && name.trim().is_empty() {
                        return out;
                    }
                    out.save = ok.then(|| name.trim().into());
                    next = Some(Players::List);
                }
            }
        }
        if let Some(n) = next {
            *self = n;
        }
        out
    }
}

/// Whether a name has every word looked for. One or two letters have to start a word, so that
/// `clarinet in a` isn't found in the middle of others.
fn is_like(name: &str, wanted: &str) -> bool {
    let plain = |s: &str| s.to_lowercase().replace('♭', "b").replace('’', "'");
    let name = plain(name);
    plain(wanted).split_whitespace().all(|w| if w.chars().count() < 3 { name.split(' ').any(|n| n.starts_with(w)) } else { name.contains(w) })
}

/// One instrument with its buttons. Says whether it is to be renamed.
fn line(ui: &mut Ui, i: usize, player: &Instrument, n: usize, change: &mut Option<Change>) -> bool {
    ui.horizontal(|ui| {
        ui.with_layout(Flow::right_to_left(Align::Center), |ui| {
            // Clear of the scroll bar.
            ui.add_space(6.0);
            if ui.add_enabled(n > 1, Button::new("Remove")).clicked() {
                *change = Some(Change::Remove(i));
            }
            let step = |sign: &str| Button::new(sign.to_string()).min_size(vec2(TOUCH * 0.8, 0.0));
            if ui.add_enabled(i + 1 < n, step("⏷")).named("Move down").clicked() {
                *change = Some(Change::Move(i, i + 1));
            }
            if ui.add_enabled(i > 0, step("⏶")).named("Move up").clicked() {
                *change = Some(Change::Move(i, i - 1));
            }
            let name = Button::new(&player.name).right_text("").truncate().min_size(vec2(ui.available_width(), 0.0));
            ui.add(name).on_hover_text("Rename").clicked()
        })
        .inner
    })
    .inner
}

impl Change {
    /// Makes the change to a list that has no music yet.
    pub fn make(self, players: &mut Vec<Instrument>) {
        match self {
            Change::Add(i) => players.insert(place(players.iter(), &i), i),
            Change::Remove(at) => drop(players.remove(at)),
            Change::Move(from, to) => players.swap(from, to),
            Change::Rename(at, name, short) => {
                (players[at].name, players[at].short) = (name, short);
                return;
            }
        }
        number(players.iter_mut());
    }

    /// Makes the change to a score.
    pub fn edit(self, t: &mut Tx) {
        match self {
            Change::Add(i) => t.add_player(i),
            Change::Remove(at) => t.drop_player(at),
            Change::Move(from, to) => t.move_part(from, to),
            Change::Rename(at, name, short) => t.rename_part(at, &name, &short),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruments_are_found_by_parts_of_their_names() {
        let found = |w: &str| catalog().filter(|i| is_like(&i.name, w)).map(|i| i.id).collect::<Vec<_>>();
        assert_eq!(found("clarinet in A"), ["clarinet-a"]);
        assert_eq!(found("cl eb"), ["clarinet-eb"]);
        assert_eq!(found("sax bar"), ["baritone-sax"]);
        assert_eq!(found("d'am"), ["oboe-damore"]);
        assert_eq!(found("").len(), catalog().count());
        assert!(found("theremin").is_empty());
    }

    #[test]
    fn changes_to_a_new_score_and_to_one_with_music_agree() {
        let mut list = vec![instrument("oboe").unwrap(), instrument("violin").unwrap()];
        let mut doc = Document::new(Score::new("", list.clone(), 1, TimeSig::new(4, 4), Key::new(0)));
        let changes = || {
            [
                Change::Add(instrument("violin").unwrap()),
                Change::Add(instrument("flute").unwrap()),
                Change::Rename(1, "Hautbois".into(), "Hb.".into()),
                Change::Move(0, 1),
                Change::Remove(2),
            ]
        };
        changes().into_iter().for_each(|c| c.make(&mut list));
        changes().into_iter().for_each(|c| doc.edit(|t| c.edit(t)));
        let names: Vec<&str> = list.iter().map(|i| &i.name[..]).collect();
        assert_eq!(names, ["Hautbois", "Flute", "Violin"]);
        assert!(doc.score().parts.iter().map(|p| &p.instrument).eq(&list));
    }
}
