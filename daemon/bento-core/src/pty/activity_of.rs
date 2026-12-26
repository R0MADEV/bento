//! What each terminal is doing (`crate::activity`), as the manager tells it.

use super::PtyManager;

impl PtyManager {
    /// Whether the terminal is working, waiting or idle, and whether it calls
    /// for the user (`activity`); none when there is no such terminal.
    pub fn activity(&self, id: &str) -> Option<(crate::activity::Activity, Option<crate::activity::Attention>)> {
        let guard = self.instances.lock().unwrap();
        let state = guard.get(id)?.activity.lock().unwrap();
        let now = std::time::Instant::now();
        Some((state.activity(now), state.attention(now)))
    }

    /// Every terminal's activity right now (`activity::changed` tells which moved).
    pub fn activities(&self) -> Vec<crate::activity::Seen> {
        let guard = self.instances.lock().unwrap();
        let now = std::time::Instant::now();
        let mut seen = Vec::new();
        for (id, instance) in guard.iter() {
            let state = instance.activity.lock().unwrap();
            seen.push(crate::activity::Seen { id: id.clone(), activity: state.activity(now), attention: state.attention(now) });
        }
        seen
    }

    /// A client shows the terminal to the user: it no longer calls for them.
    pub fn seen(&self, id: &str) {
        let guard = self.instances.lock().unwrap();
        if let Some(instance) = guard.get(id) {
            instance.activity.lock().unwrap().attended();
        }
    }
}
