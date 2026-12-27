//! Every score the user has, kept in the app: as files of a folder, or in the browser's database.

#[cfg(target_arch = "wasm32")]
#[path = "browser.rs"]
mod platform;
#[cfg(not(target_arch = "wasm32"))]
#[path = "native.rs"]
mod platform;

mod versions;

pub use platform::Shelf;
#[cfg(not(target_arch = "wasm32"))]
pub use platform::id_of;
#[cfg(target_arch = "wasm32")]
pub use platform::prepare;

use score::{Score, glance};

/// The key under which the open score's id is remembered.
pub const OPEN: &str = "open";

/// What can be said of a score without opening it.
#[derive(Clone, PartialEq, Debug)]
pub struct Entry {
    pub id: String,
    pub title: String,
    pub composer: String,
    pub parts: usize,
    /// When it was last changed, in seconds since 1970.
    pub changed: u64,
}

pub enum Event {
    /// Every score, the last changed first.
    Listed(Vec<Entry>),
    Opened { id: String, text: String },
    /// When there are earlier versions of a score from, the newest first.
    Versions(Vec<u64>),
    /// One of those, to go on with or to have beside the score.
    Version { at: u64, text: String, copy: bool },
    /// A score has been stored for good.
    Kept,
    /// One couldn't be, and why.
    NotKept(String),
    /// Something else went wrong.
    Trouble(String),
}

fn entry(id: String, text: &str, changed: u64) -> Option<Entry> {
    let seen = glance(text)?;
    Some(Entry { id, title: seen.title, composer: seen.composer, parts: seen.parts, changed })
}

fn sorted(mut all: Vec<Entry>) -> Vec<Entry> {
    all.sort_by(|a, b| b.changed.cmp(&a.changed).then_with(|| a.title.cmp(&b.title)));
    all
}

/// How long ago that was, or the date if it was more than a week.
pub fn ago(changed: u64, now: u64) -> String {
    let several = |n: u64, what: &str| if n == 1 { format!("1 {what} ago") } else { format!("{n} {what}s ago") };
    match now.saturating_sub(changed) {
        0..60 => "just now".into(),
        s @ 60..3600 => several(s / 60, "minute"),
        s @ 3600..86400 => several(s / 3600, "hour"),
        s @ 86400..691_200 => several(s / 86400, "day"),
        _ => {
            // Days to a date: years begin in March, so that leap days come last.
            let days = changed as i64 / 86400 + 719_468;
            let era = days.div_euclid(146_097);
            let day = days.rem_euclid(146_097);
            let year = (day - day / 1460 + day / 36524 - day / 146_096) / 365;
            let rest = day - (365 * year + year / 4 - year / 100);
            let month = (5 * rest + 2) / 153;
            let date = rest - (153 * month + 2) / 5 + 1;
            const NAMES: [&str; 12] = ["March", "April", "May", "June", "July", "August", "September", "October", "November", "December", "January", "February"];
            format!("{date} {} {}", NAMES[month as usize], year + era * 400 + i64::from(month >= 10))
        }
    }
}

/// What to call a score that is shown among others.
pub fn title(s: &Score) -> &str {
    if s.header.title.trim().is_empty() { "Untitled" } else { &s.header.title }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_told_in_words() {
        let now = 1_800_000_000;
        let told = |s: u64| ago(now - s, now);
        assert_eq!([0, 59, 60, 7200, 86400, 600_000].map(told), ["just now", "just now", "1 minute ago", "2 hours ago", "1 day ago", "6 days ago"]);
        assert_eq!(ago(now + 50, now), "just now", "clocks go back");
        for (t, date) in [(0, "1 January 1970"), (951_782_400, "29 February 2000"), (951_868_800, "1 March 2000"), (1_767_225_599, "31 December 2025")] {
            assert_eq!(ago(t, 4_000_000_000), date);
        }
    }
}
