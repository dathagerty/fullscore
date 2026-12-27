//! Scores in the browser's database. The simpler storage beside it holds only a few megabytes,
//! which one long symphony can fill.

use super::{Entry, Event, OPEN, entry, sorted, versions};
use eframe::egui::Context;
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::mpsc::{Receiver, Sender, channel};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{IdbDatabase, IdbObjectStore, IdbRequest, IdbTransaction, IdbTransactionMode as Mode};

/// The scores themselves, and apart from them what the list says of each.
const SCORES: &str = "scores";
const ENTRIES: &str = "entries";

/// Earlier versions, by id and time. In a database of their own: another store in the first would keep
/// the app from opening while an older one is open in another tab.
const VERSIONS: &str = "versions";

/// The id and text of the score that was open last.
type Last = Option<(String, String)>;

thread_local! {
    static READY: RefCell<Option<(IdbDatabase, Last)>> = RefCell::default();
    /// When the newest version of each score is from, once that has been looked up.
    static NEWEST: RefCell<HashMap<String, u64>> = RefCell::default();
}

/// Opens the database before the app starts, as the app can't wait.
pub async fn prepare() {
    let Ok(db) = open("fullscore", &[SCORES, ENTRIES]).await else { return };
    let last = web_sys::window().and_then(|w| w.local_storage().ok()??.get_item(OPEN).ok()?);
    let text = match &last {
        Some(id) => text(&db, id).await.ok().flatten(),
        None => None,
    };
    READY.set(Some((db, last.zip(text))));
}

async fn open(name: &str, stores: &'static [&'static str]) -> Result<IdbDatabase, JsValue> {
    let factory = web_sys::window().and_then(|w| w.indexed_db().ok()?).ok_or("no database")?;
    let request = factory.open_with_u32(name, 1)?;
    let r = request.clone();
    let make = Closure::once_into_js(move || -> Result<(), JsValue> {
        let db: IdbDatabase = r.result()?.dyn_into()?;
        for s in stores {
            db.create_object_store(s)?;
        }
        Ok(())
    });
    request.set_onupgradeneeded(Some(make.unchecked_ref()));
    answer(&request).await?.dyn_into()
}

/// Listens at once and not when awaited: of two requests, both may be done by the end of the first.
fn answer(r: &IdbRequest) -> impl Future<Output = Result<JsValue, JsValue>> + use<> {
    let r = r.clone();
    let done = JsFuture::from(js_sys::Promise::new(&mut |yes, no| {
        r.set_onsuccess(Some(&yes));
        r.set_onerror(Some(&no));
    }));
    async move {
        done.await?;
        r.result()
    }
}

async fn finished(t: &IdbTransaction) -> Result<JsValue, JsValue> {
    JsFuture::from(js_sys::Promise::new(&mut |yes, no| {
        t.set_oncomplete(Some(&yes));
        t.set_onerror(Some(&no));
        t.set_onabort(Some(&no));
    }))
    .await
}

async fn text(db: &IdbDatabase, id: &str) -> Result<Option<String>, JsValue> {
    let r = db.transaction_with_str(SCORES)?.object_store(SCORES)?.get(&id.into())?;
    Ok(answer(&r).await?.as_string())
}

/// What goes on with the store of earlier versions, once that is open.
async fn old(mode: Mode) -> Result<IdbObjectStore, JsValue> {
    open("fullscore-versions", &[VERSIONS]).await?.transaction_with_str_and_mode(VERSIONS, mode)?.object_store(VERSIONS)
}

fn key(id: &str, at: u64) -> JsValue {
    format!("{id} {at}").into()
}

/// When there are versions of a score from, the newest first.
async fn times(id: &str) -> Result<Vec<u64>, JsValue> {
    let keys: js_sys::Array = answer(&old(Mode::Readonly).await?.get_all_keys()?).await?.dyn_into()?;
    let mut all: Vec<u64> = keys.iter().filter_map(|k| k.as_string()?.strip_prefix(id)?.strip_prefix(' ')?.parse().ok()).collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    Ok(all)
}

/// Adds an earlier version, and removes those that are no longer needed.
async fn keep(id: &str, at: u64, text: &str) -> Result<(), JsValue> {
    let mut all = times(id).await?;
    all.push(at);
    let store = old(Mode::Readwrite).await?;
    store.put_with_key(&js_sys::Uint8Array::from(&versions::pack(text)[..]), &key(id, at))?;
    for t in versions::spare(&all, Shelf::now()) {
        store.delete(&key(id, t))?;
    }
    Ok(())
}

async fn forget(id: &str) -> Result<(), JsValue> {
    let all = times(id).await?;
    let store = old(Mode::Readwrite).await?;
    all.into_iter().try_for_each(|t| store.delete(&key(id, t)).map(drop))
}

#[derive(Serialize, Deserialize)]
struct Card {
    title: String,
    composer: String,
    parts: usize,
    changed: u64,
}

pub struct Shelf {
    db: Option<IdbDatabase>,
    last: Last,
    ctx: Context,
    tx: Sender<Event>,
    rx: Receiver<Event>,
}

impl Shelf {
    pub fn new(ctx: Context) -> Shelf {
        let (db, last) = READY.take().unzip();
        let (tx, rx) = channel();
        Shelf { db, last: last.flatten(), ctx, tx, rx }
    }

    pub fn works(&self) -> bool {
        self.db.is_some()
    }

    /// A score's text at once, for starting with: only the one that was open last.
    pub fn read(&self, id: &str) -> Option<String> {
        self.last.as_ref().filter(|l| l.0 == id).map(|l| l.1.clone())
    }

    /// Tells the app something once it is known.
    fn later(&self, what: impl Future<Output = Event> + 'static) {
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        spawn_local(async move {
            let _ = tx.send(what.await);
            ctx.request_repaint();
        });
    }

    pub fn get(&self, id: &str) {
        let Some(db) = self.db.clone() else { return };
        let id = id.to_string();
        self.later(async move {
            match text(&db, &id).await {
                Ok(Some(text)) => Event::Opened { id, text },
                _ => Event::Trouble("Couldn't open the score. The browser no longer has it.".into()),
            }
        });
    }

    /// Changes both stores together. That is begun at once, so that a page being closed still does it
    /// and changes happen in the order they were asked for.
    fn change(&self, f: impl Fn(&IdbObjectStore, &IdbObjectStore) -> Result<(), JsValue>) -> Result<IdbTransaction, JsValue> {
        let db = self.db.as_ref().ok_or("no database")?;
        let stores: js_sys::Array = [SCORES, ENTRIES].into_iter().map(JsValue::from).collect();
        let t = db.transaction_with_str_sequence_and_mode(&stores, Mode::Readwrite)?;
        f(&t.object_store(SCORES)?, &t.object_store(ENTRIES)?)?;
        Ok(t)
    }

    /// Stores a score, as a new one if it has no id yet. Returns its id.
    pub fn put(&self, id: Option<&str>, _name: Option<&str>, text: String) -> Option<String> {
        let id = id.map_or_else(|| format!("{:x}-{:x}", js_sys::Date::now() as u64, (js_sys::Math::random() * 1e9) as u64), String::from);
        let card = entry(id.clone(), &text, Shelf::now()).map(|e| Card { title: e.title, composer: e.composer, parts: e.parts, changed: e.changed });
        let card = serde_json::to_string(&card?).ok()?;
        self.remember(&id);
        let begun = self.change(|scores, entries| {
            scores.put_with_key(&JsValue::from(&text[..]), &JsValue::from(&id[..]))?;
            entries.put_with_key(&JsValue::from(&card[..]), &JsValue::from(&id[..]))?;
            Ok(())
        });
        self.later(async move {
            let done = match begun {
                Ok(t) => finished(&t).await.is_ok(),
                Err(_) => false,
            };
            if done { Event::Kept } else { Event::NotKept("The browser couldn’t save the score. It may be out of room: save a copy to a file.".into()) }
        });
        Some(id)
    }

    /// Keeps the score as it is stored as an earlier version, if it is time for one. It is asked for
    /// at once, before anything takes its place. If it fails, the score itself is still saved, so
    /// nothing is said.
    fn remember(&self, id: &str) {
        let (id, now) = (id.to_string(), Shelf::now());
        let newest = NEWEST.with_borrow(|n| n.get(&id).copied());
        if newest.is_some_and(|n| !versions::is_due(Some(n), now, now)) {
            return;
        }
        let ask = |store: &str| -> Result<_, JsValue> {
            let db = self.db.as_ref().ok_or("no database")?;
            Ok(answer(&db.transaction_with_str(store)?.object_store(store)?.get(&JsValue::from(&id[..]))?))
        };
        let (Ok(text), Ok(card)) = (ask(SCORES), ask(ENTRIES)) else { return };
        spawn_local(async move {
            let done = async {
                let (text, card) = (text.await?.as_string(), card.await?.as_string());
                let Some((text, card)) = text.zip(card.and_then(|c| serde_json::from_str::<Card>(&c).ok())) else { return Ok(()) };
                let last = times(&id).await?.first().copied();
                let due = versions::is_due(last, card.changed, now);
                if due {
                    keep(&id, card.changed, &text).await?;
                }
                if let Some(newest) = if due { Some(card.changed) } else { last } {
                    NEWEST.with_borrow_mut(|n| n.insert(id, newest));
                }
                Ok::<_, JsValue>(())
            };
            let _ = done.await;
        });
    }

    pub fn keep_version(&self, id: &str, at: u64, text: &str) {
        let (id, text) = (id.to_string(), text.to_string());
        NEWEST.with_borrow_mut(|n| n.insert(id.clone(), at));
        spawn_local(async move { drop(keep(&id, at, &text).await) });
    }

    /// Asks when there are earlier versions from.
    pub fn list_versions(&self, id: &str) {
        let id = id.to_string();
        self.later(async move { Event::Versions(times(&id).await.unwrap_or_default()) });
    }

    pub fn get_version(&self, id: &str, at: u64, copy: bool) {
        let id = id.to_string();
        self.later(async move {
            let found = async { answer(&old(Mode::Readonly).await?.get(&key(&id, at))?).await?.dyn_into::<js_sys::Uint8Array>() };
            match found.await.ok().and_then(|b| versions::unpack(&b.to_vec())) {
                Some(text) => Event::Version { at, text, copy },
                None => Event::Trouble("Couldn't open that version. The browser no longer has it.".into()),
            }
        });
    }

    pub fn remove(&self, id: &str) {
        let gone = id.to_string();
        spawn_local(async move { drop(forget(&gone).await) });
        let done = self.change(|scores, entries| {
            scores.delete(&JsValue::from(id))?;
            entries.delete(&JsValue::from(id))?;
            Ok(())
        });
        if done.is_err() {
            let _ = self.tx.send(Event::Trouble("The browser couldn’t delete the score.".into()));
        }
    }

    pub fn list(&self) {
        let Some(db) = self.db.clone() else { return };
        self.later(async move {
            match all(&db).await {
                Ok(l) => Event::Listed(sorted(l)),
                Err(_) => Event::Trouble("The browser couldn’t list the scores.".into()),
            }
        });
    }

    pub fn events(&self) -> Vec<Event> {
        self.rx.try_iter().collect()
    }

    pub fn now() -> u64 {
        (js_sys::Date::now() / 1000.0) as u64
    }
}

async fn all(db: &IdbDatabase) -> Result<Vec<Entry>, JsValue> {
    let store = db.transaction_with_str(ENTRIES)?.object_store(ENTRIES)?;
    let (keys, cards) = (answer(&store.get_all_keys()?), answer(&store.get_all()?));
    let (keys, cards): (js_sys::Array, js_sys::Array) = (keys.await?.dyn_into()?, cards.await?.dyn_into()?);
    let one = |(id, card): (JsValue, JsValue)| {
        let c: Card = serde_json::from_str(&card.as_string()?).ok()?;
        Some(Entry { id: id.as_string()?, title: c.title, composer: c.composer, parts: c.parts, changed: c.changed })
    };
    Ok(keys.iter().zip(cards.iter()).filter_map(one).collect())
}
