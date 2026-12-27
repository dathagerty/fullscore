//! Scores as files in a folder of the app's own, or on iOS in the one that the Files app shows.
//! They are named after their titles, and others may add to them or take them away.

use super::{Entry, Event, entry, sorted};
use crate::files::{EXTENSION, file_name};
use eframe::egui::Context;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::UNIX_EPOCH;

pub struct Shelf {
    folder: Option<PathBuf>,
    ctx: Context,
    tx: Sender<Event>,
    rx: Receiver<Event>,
}

fn folder() -> Option<PathBuf> {
    if cfg!(target_os = "ios") {
        return std::env::home_dir().map(|h| h.join("Documents"));
    }
    eframe::storage_dir("fullscore").map(|d| d.join("scores"))
}

/// The id of the score that a file holds, if it is one of ours: other apps show the folder too.
pub fn id_of(path: &Path) -> Option<String> {
    id_in(&folder()?, path)
}

fn id_in(folder: &Path, path: &Path) -> Option<String> {
    // The same folder can have several names.
    let ours = path.parent()?.canonicalize().ok()? == folder.canonicalize().ok()?;
    let id = path.file_stem()?.to_str()?;
    (ours && path.extension()? == EXTENSION && path.exists()).then(|| id.into())
}

impl Shelf {
    pub fn new(ctx: Context) -> Shelf {
        Shelf::at(folder().filter(|d| std::fs::create_dir_all(d).is_ok()), ctx)
    }

    fn at(folder: Option<PathBuf>, ctx: Context) -> Shelf {
        let (tx, rx) = channel();
        Shelf { folder, ctx, tx, rx }
    }

    pub fn works(&self) -> bool {
        self.folder.is_some()
    }

    fn path(&self, id: &str) -> Option<PathBuf> {
        Some(self.folder.as_ref()?.join(format!("{id}.{EXTENSION}")))
    }

    /// A score's text at once, for starting with.
    pub fn read(&self, id: &str) -> Option<String> {
        std::fs::read_to_string(self.path(id)?).ok()
    }

    pub fn get(&self, id: &str) {
        let _ = self.tx.send(match self.read(id) {
            Some(text) => Event::Opened { id: id.into(), text },
            None => Event::Trouble(format!("Couldn't open {id}. Its file has gone or can't be read.")),
        });
    }

    /// Stores a score, as a new one if it has no id yet. With a name, that is what it is called from
    /// now on. Returns its id, which goes with the name.
    pub fn put(&self, id: Option<&str>, name: Option<&str>, text: String) -> Option<String> {
        let folder = self.folder.as_deref()?;
        let new = match (id, name) {
            (Some(id), None) => id.to_string(),
            (_, name) => free(folder, name.unwrap_or_default(), id),
        };
        let path = self.path(&new)?;
        // Written beside and then swapped, so that stopping halfway leaves the last whole one.
        let part = folder.join(format!(".{new}.part"));
        match write(&part, &text).and_then(|()| std::fs::rename(&part, &path)) {
            Ok(()) => {
                if let Some(old) = id.filter(|i| *i != new) {
                    self.remove(old);
                }
                let _ = self.tx.send(Event::Kept);
                Some(new)
            }
            Err(e) => {
                let _ = std::fs::remove_file(part);
                let _ = self.tx.send(Event::NotKept(format!("Couldn't save the score: {e}.")));
                id.map(String::from)
            }
        }
    }

    pub fn remove(&self, id: &str) {
        if let Some(Err(e)) = self.path(id).map(std::fs::remove_file)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            let _ = self.tx.send(Event::Trouble(format!("Couldn't delete {id}: {e}.")));
        }
    }

    /// Asks for everything there is. Reading much takes a while, so the answer comes later.
    pub fn list(&self) {
        let (folder, tx, ctx) = (self.folder.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Listed(folder.map(|f| all(&f)).unwrap_or_default()));
            ctx.request_repaint();
        });
    }

    pub fn events(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }

    pub fn now() -> u64 {
        std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
    }
}

fn write(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut f = std::fs::File::create(path)?;
    f.write_all(text.as_bytes())?;
    f.sync_all()
}

/// A name that no other score has, with a number if need be.
fn free(folder: &Path, title: &str, own: Option<&str>) -> String {
    let mut name = file_name(title, "");
    name.pop();
    // Some systems take no more than 255 bytes, with the ending and number.
    while name.len() > 200 {
        name.pop();
    }
    let name = name.trim_end();
    let taken = |n: &str| own != Some(n) && folder.join(format!("{n}.{EXTENSION}")).exists();
    let numbered = (2..).map(|n| format!("{name} {n}"));
    std::iter::once(name.to_string()).chain(numbered).find(|n| !taken(n)).unwrap_or_default()
}

fn all(folder: &Path) -> Vec<Entry> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let one = |f: std::fs::DirEntry| {
        let path = f.path();
        let id = path.file_stem()?.to_str()?.to_string();
        if path.extension()? != EXTENSION || id.starts_with('.') {
            return None;
        }
        let changed = f.metadata().ok()?.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
        entry(id, &std::fs::read_to_string(&path).ok()?, changed)
    };
    sorted(files.filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use score::{Key, Score, TimeSig, instrument, to_json};

    fn text(title: &str) -> String {
        to_json(&Score::new(title, vec![instrument("oboe").unwrap()], 1, TimeSig::new(4, 4), Key::new(0)))
    }

    #[test]
    fn scores_are_kept_as_files_named_after_them() {
        let dir = std::env::temp_dir().join(format!("fullscore-shelf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let s = Shelf::at(Some(dir.clone()), Context::default());
        let files = || {
            let mut f: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
            f.sort();
            f
        };
        let a = s.put(None, Some("Overture"), text("Overture")).unwrap();
        let b = s.put(None, Some("Overture"), text("Overture")).unwrap();
        assert_eq!((&a[..], &b[..]), ("Overture", "Overture 2"));
        // Changed without a new title, one stays where it is; with one, its file moves.
        assert_eq!(s.put(Some(&b), None, text("Overture")).unwrap(), b);
        let b = s.put(Some(&b), Some("Finale: Presto/Allegro"), text("Finale")).unwrap();
        assert_eq!(files(), ["Finale- Presto-Allegro.fullscore", "Overture.fullscore"]);
        assert_eq!(s.put(Some(&a), Some("Overture"), text("Overture")).unwrap(), a, "its own name is not taken");
        let blank = s.put(None, Some(" "), text("")).unwrap();
        assert_eq!(blank, "Untitled");
        let long = s.put(None, Some(&"ř".repeat(300)), text("ř")).unwrap();
        assert_eq!(long.len(), 200);
        s.remove(&long);
        s.remove(&blank);
        s.remove("never there");
        let given = [dir.join("Overture.fullscore"), dir.join("Gone.fullscore"), std::env::temp_dir().join("Overture.fullscore")];
        assert_eq!(given.map(|p| id_in(&dir.join("."), &p)), [Some(a.clone()), None, None]);
        // What others leave there is no trouble.
        std::fs::write(dir.join("Notes.txt"), "hello").unwrap();
        std::fs::write(dir.join("Broken.fullscore"), "{").unwrap();
        let mut found: Vec<_> = all(&dir).into_iter().map(|e| (e.id, e.title, e.parts)).collect();
        found.sort();
        assert_eq!(found, [(b.clone(), "Finale".into(), 1), (a.clone(), "Overture".into(), 1)]);
        assert_eq!(s.read(&a), Some(text("Overture")));
        s.get("Nothing");
        let events = s.events();
        assert!(matches!(events.last(), Some(Event::Trouble(_))));
        assert_eq!(events.iter().filter(|e| matches!(e, Event::Kept)).count(), 7);
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(s.put(Some(&a), None, text("Overture")), Some(a), "what can't be saved keeps its place");
        assert!(matches!(s.events()[..], [Event::NotKept(_)]));
    }
}
