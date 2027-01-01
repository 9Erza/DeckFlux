//! Readings that may take seconds (a program, a web address, the weather). Each
//! is asked on its own thread, only while a screen shows it, and the screen gets
//! the last answer at once.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

/// What a feed last answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub text: String,
    /// Marks the screen, for an address that is down for example.
    pub alert: Option<[u8; 3]>,
    /// The WMO weather code, of a forecast.
    pub sky: Option<u8>,
}

#[derive(Default)]
struct Entry {
    reading: Option<Reading>,
    /// When to ask next; `None` is now.
    next: Option<Instant>,
    busy: bool,
}

/// How soon a failed question is asked again, at the latest.
const RETRY: Duration = Duration::from_secs(30);

#[derive(Clone, Default)]
pub struct Feeds(Arc<Mutex<HashMap<String, Entry>>>);

impl Feeds {
    /// The last reading under `key`, asking `job` for a new one if `every` has
    /// passed. `job` answers with the reading and whether it succeeded.
    pub fn get(
        &self,
        key: String,
        every: Duration,
        job: impl FnOnce() -> (Reading, bool) + Send + 'static,
    ) -> Option<Reading> {
        let mut entries = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        if entries.len() > 64 {
            let stale_cut = now.checked_sub(Duration::from_secs(3600));
            entries.retain(|k, e| {
                k == &key || e.busy || stale_cut.is_none_or(|cut| e.next.is_some_and(|n| n > cut))
            });
            if entries.len() > 64 {
                entries.retain(|k, e| k == &key || e.busy);
            }
        }
        let entry = entries.entry(key.clone()).or_default();
        let last = entry.reading.clone();
        if !entry.busy && entry.next.is_none_or(|next| next <= now) {
            entry.busy = true;
            let all = self.0.clone();
            thread::spawn(move || {
                let (reading, ok) = job();
                let wait = if ok { every } else { every.min(RETRY) };
                let mut entries = all.lock().unwrap_or_else(|e| e.into_inner());
                let next = Some(Instant::now() + wait);
                entries.insert(key, Entry { reading: Some(reading), next, busy: false });
            });
        }
        last
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_once_until_the_time_has_passed() {
        let feeds = Feeds::default();
        let ask = || {
            feeds.get("a".into(), Duration::from_secs(60), || {
                (Reading { text: "x".into(), alert: None, sky: None }, true)
            })
        };
        assert_eq!(ask(), None);
        for _ in 0..200 {
            if ask().is_some() {
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(ask().map(|r| r.text).as_deref(), Some("x"));
    }

    #[test]
    fn prunes_stale_entries_above_cap() {
        let feeds = Feeds::default();
        {
            let mut map = feeds.0.lock().unwrap();
            let old = Instant::now().checked_sub(Duration::from_secs(7200));
            for i in 0..70 {
                map.insert(
                    format!("k{i}"),
                    Entry { reading: None, next: old, busy: false },
                );
            }
        }
        let _ = feeds.get("fresh".into(), Duration::from_secs(60), || {
            (Reading { text: "ok".into(), alert: None, sky: None }, true)
        });
        assert!(feeds.0.lock().unwrap().len() <= 2);
    }
}
