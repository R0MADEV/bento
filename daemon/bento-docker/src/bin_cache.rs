//! Where the docker binary is, worked out once. Every docker request ran
//! `docker --version` first (and a login shell when it wasn't on PATH):
//! about 10-20ms on each list, log and action.

use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long "not installed" is believed before looking again: docker may be
/// installed while Bento runs.
pub const MISSING_RECHECK: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct BinCache {
    seen: Mutex<Option<(Option<String>, Instant)>>,
}

impl BinCache {
    /// The binary, from `resolve` the first time; a found one is kept for good.
    pub fn get(&self, now: Instant, resolve: impl FnOnce() -> Option<String>) -> Option<String> {
        let mut seen = self.seen.lock().unwrap();
        if let Some((found, at)) = seen.as_ref() {
            let is_still_believed = found.is_some() || now.saturating_duration_since(*at) < MISSING_RECHECK;
            if is_still_believed {
                return found.clone();
            }
        }
        let found = resolve();
        *seen = Some((found.clone(), now));
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_found_binary_is_looked_for_once() {
        let cache = BinCache::default();
        let looked = Cell::new(0);
        let start = Instant::now();
        for minutes in 0..5 {
            let found = cache.get(start + Duration::from_secs(60 * minutes), || {
                looked.set(looked.get() + 1);
                Some("docker".into())
            });
            assert_eq!(found.as_deref(), Some("docker"));
        }
        assert_eq!(looked.get(), 1);
    }

    #[test]
    fn a_missing_binary_is_looked_for_again_after_a_while() {
        let cache = BinCache::default();
        let looked = Cell::new(0);
        let start = Instant::now();
        let missing = || {
            looked.set(looked.get() + 1);
            None
        };
        assert_eq!(cache.get(start, missing), None);
        assert_eq!(cache.get(start + Duration::from_secs(5), missing), None);
        assert_eq!(looked.get(), 1);
        assert_eq!(cache.get(start + MISSING_RECHECK + Duration::from_secs(1), || Some("/opt/docker".into())).as_deref(), Some("/opt/docker"));
    }
}
