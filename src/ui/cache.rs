//! Short-lived cache for things the UI shows every frame but that cost disk
//! I/O to compute (instance lists, mod folders, saves, theme / cat folders).
//!
//! egui redraws up to 60 times a second; reading a folder of 300 mods or
//! parsing every version JSON on each of those frames makes the window stutter,
//! especially on Windows with antivirus scanning each access. Entries live for
//! `TTL`, and `invalidate()` drops everything at once after anything that may
//! have changed the disk (a task finished, a toast arrived, the page changed).

use std::any::Any;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const TTL: Duration = Duration::from_millis(1500);

type Entry = (Instant, Box<dyn Any + Send>);

fn map() -> &'static Mutex<HashMap<String, Entry>> {
    static M: std::sync::OnceLock<Mutex<HashMap<String, Entry>>> = std::sync::OnceLock::new();
    M.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Value for `key`, recomputed with `f` when missing or older than the TTL.
pub fn get<T: Clone + Send + 'static>(key: &str, f: impl FnOnce() -> T) -> T {
    if let Some((at, v)) = map().lock().unwrap().get(key) {
        if at.elapsed() < TTL {
            if let Some(v) = v.downcast_ref::<T>() {
                return v.clone();
            }
        }
    }
    // Compute outside the lock: `f` may itself use the cache.
    let v = f();
    map().lock().unwrap().insert(key.to_string(), (Instant::now(), Box::new(v.clone())));
    v
}

/// Forget everything (call after actions that change files on disk).
pub fn invalidate() {
    map().lock().unwrap().clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caches_and_invalidates() {
        let mut calls = 0;
        let a: u32 = get("t-k", || {
            calls += 1;
            7
        });
        let b: u32 = get("t-k", || {
            calls += 1;
            8
        });
        assert_eq!((a, b, calls), (7, 7, 1));
        invalidate();
        let c: u32 = get("t-k", || 9);
        assert_eq!(c, 9);
    }
}
