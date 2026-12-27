//! Which earlier versions of a score to keep, and how they are stored. The score is saved every few
//! seconds in place of what was there, and can only be undone while it is open.

/// How far apart they are at least.
const APART: u64 = 600;

/// Whether what is about to be replaced should be kept as a version: it was saved at `was`, and the
/// newest version is from `last`.
pub fn is_due(last: Option<u64>, was: u64, now: u64) -> bool {
    last.is_none_or(|l| was > l && now >= l + APART)
}

/// Those that can go: of the last hour all stay, then one for each hour, after a day one for each day,
/// after a month one for each week, and after a year one for every four.
pub fn spare(times: &[u64], now: u64) -> Vec<u64> {
    const DAY: u64 = 86400;
    let mut times = times.to_vec();
    times.sort_unstable_by(|a, b| b.cmp(a));
    let stretch = |t: u64| match now.saturating_sub(t) {
        0..3600 => (1, t),
        3600..DAY => (3600, t / 3600),
        a if a < 31 * DAY => (DAY, t / DAY),
        a if a < 366 * DAY => (7 * DAY, t / (7 * DAY)),
        _ => (28 * DAY, t / (28 * DAY)),
    };
    // The newest of each stretch stays.
    times.windows(2).filter(|w| stretch(w[0]) == stretch(w[1])).map(|w| w[1]).collect()
}

pub fn pack(text: &str) -> Vec<u8> {
    miniz_oxide::deflate::compress_to_vec_zlib(text.as_bytes(), 6)
}

pub fn unpack(bytes: &[u8]) -> Option<String> {
    String::from_utf8(miniz_oxide::inflate::decompress_to_vec_zlib(bytes).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_get_rarer_with_age() {
        let (minute, hour, day) = (60, 3600, 86400);
        let start = 20_000 * day;
        let mut kept: Vec<u64> = Vec::new();
        // Someone who writes for three hours every day of two years.
        let mut now = start;
        for d in 0..730 {
            for t in (0..3 * hour).step_by(5) {
                now = start + d * day + t;
                if is_due(kept.iter().max().copied(), now - 5, now) {
                    kept.push(now - 5);
                    let gone = spare(&kept, now);
                    kept.retain(|k| !gone.contains(k));
                }
            }
        }
        let within = |from: u64, to: u64| kept.iter().filter(|k| (from..to).contains(&(now - *k))).count();
        assert!((5..=6).contains(&within(0, hour)), "{}", within(0, hour));
        assert!((2..=4).contains(&within(hour, day)));
        assert!((29..=31).contains(&within(day, 31 * day)));
        assert!((47..=49).contains(&within(31 * day, 366 * day)));
        assert!((12..=14).contains(&within(366 * day, 740 * day)));
        assert!(!is_due(Some(now), now, now + hour), "nothing has changed since");
        assert!(!is_due(Some(now), now + minute, now + 2 * minute));
        assert!(is_due(Some(now), now + minute, now + day), "how it was left yesterday");
    }

    #[test]
    fn text_is_stored_small() {
        let text = "{\"dur\":\"quarter\"},".repeat(1000);
        let small = pack(&text);
        assert!(small.len() < text.len() / 20);
        assert_eq!(unpack(&small), Some(text));
        assert_eq!(unpack(b"nonsense"), None);
    }
}
