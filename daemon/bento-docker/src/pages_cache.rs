//! Opening a worktree's pages asks Docker a lot (each container's ports and
//! address, what each app announces) and may start its gateway. None of it
//! changes while the worktree's containers do not, so the answer is kept per
//! worktree under a fingerprint of its containers, and a gateway already
//! running with the same configuration is kept as it is.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crate::pages::is_bento_helper;
use crate::{task_containers, Container};

/// What the worktree's own containers are now: which ones, which instance
/// (id), in which state. Bento's helpers are not the project's.
pub fn stack_fingerprint(worktree_path: &str, containers: &[Container]) -> String {
    let stack = bento_core::worktree_names::stack_name(worktree_path);
    let folder = stack.as_str();
    let mut parts: Vec<String> = vec![];
    for container in task_containers(worktree_path, containers) {
        if is_bento_helper(&container.name, folder) {
            continue;
        }
        parts.push(format!("{}:{}:{}", container.name, container.id, container.state));
    }
    parts.sort_unstable();
    parts.join("|")
}

/// How long an answer read while a service was still starting (listening on
/// nothing yet) is kept: a Go build or a `pnpm install` can take minutes
/// before its port opens, and the gateway has to follow it.
pub const STARTING_RECHECK: Duration = Duration::from_secs(5);

/// How long after its containers change a worktree is asked again for a
/// service listening on nothing: past it, that one is a worker that never
/// listens, and asking Docker every few seconds would only cost.
pub const STARTING_WINDOW: Duration = Duration::from_secs(10 * 60);

struct Entry<T> {
    fingerprint: String,
    pages: T,
    // When it was read, for an answer read while a service was starting.
    starting_at: Option<Instant>,
    // When the first answer for these containers found a service starting.
    starting_since: Option<Instant>,
}

pub struct PagesCache<T> {
    entries: HashMap<String, Entry<T>>,
}

impl<T> Default for PagesCache<T> {
    fn default() -> Self {
        PagesCache { entries: HashMap::new() }
    }
}

impl<T: Clone> PagesCache<T> {
    pub fn get(&self, worktree_path: &str, fingerprint: &str) -> Option<T> {
        self.get_at(worktree_path, fingerprint, Instant::now())
    }

    /// The answer kept for the worktree, while its fingerprint holds and, if
    /// it was read while a service was starting, for `STARTING_RECHECK`.
    pub fn get_at(&self, worktree_path: &str, fingerprint: &str, now: Instant) -> Option<T> {
        let entry = self.entries.get(worktree_path)?;
        if entry.fingerprint != fingerprint {
            return None;
        }
        let (Some(read_at), Some(since)) = (entry.starting_at, entry.starting_since) else {
            return Some(entry.pages.clone());
        };
        let gave_up = read_at.saturating_duration_since(since) >= STARTING_WINDOW;
        if !gave_up && now.saturating_duration_since(read_at) >= STARTING_RECHECK {
            return None;
        }
        Some(entry.pages.clone())
    }

    pub fn put(&mut self, worktree_path: &str, fingerprint: String, pages: T) {
        self.put_at(worktree_path, fingerprint, pages, None);
    }

    /// Keeps `pages`; `starting_at` is when they were read, when a service
    /// was still starting then.
    pub fn put_at(&mut self, worktree_path: &str, fingerprint: String, pages: T, starting_at: Option<Instant>) {
        let starting_since = self.starting_since(worktree_path, &fingerprint, starting_at);
        let entry = Entry { fingerprint, pages, starting_at, starting_since };
        self.entries.insert(worktree_path.to_string(), entry);
    }
}

impl<T> PagesCache<T> {
    // Since when these containers have had a service starting: the earlier
    // answer's moment when it found one too, else this one's.
    fn starting_since(&self, worktree_path: &str, fingerprint: &str, starting_at: Option<Instant>) -> Option<Instant> {
        starting_at?;
        let Some(kept) = self.entries.get(worktree_path) else { return starting_at };
        if kept.fingerprint != fingerprint || kept.starting_since.is_none() {
            return starting_at;
        }
        kept.starting_since
    }
}

/// Between parts, so "ab"+"c" and "a"+"bc" differ.
const PART_END: u8 = 0;

/// A short tag of a gateway's whole configuration: a running gateway with the
/// same tag is the one wanted, so it is kept instead of recreated.
pub fn config_tag(args: &[String]) -> String {
    let mut hash = bento_core::fnv::Fnv1a::default();
    for arg in args {
        hash.write(arg.as_bytes());
        hash.write_byte(PART_END);
    }
    format!("{:016x}", hash.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port_probe::ServiceUrl;
    use crate::Container;

    fn container(id: &str, name: &str, state: &str) -> Container {
        Container { id: id.into(), name: name.into(), state: state.into(), ..Container::default() }
    }

    #[test]
    fn the_fingerprint_follows_the_worktree_containers_only() {
        let a = [container("1", "wt-web-1", "running"), container("9", "other-web-1", "running")];
        let b = [container("1", "wt-web-1", "running"), container("8", "other-db-1", "exited")];
        assert_eq!(stack_fingerprint("/r/wt", &a), stack_fingerprint("/r/wt", &b));
    }

    #[test]
    fn a_container_restarted_or_stopped_changes_the_fingerprint() {
        let before = [container("1", "wt-web-1", "running")];
        let recreated = [container("2", "wt-web-1", "running")];
        let stopped = [container("1", "wt-web-1", "exited")];
        assert_ne!(stack_fingerprint("/r/wt", &before), stack_fingerprint("/r/wt", &recreated));
        assert_ne!(stack_fingerprint("/r/wt", &before), stack_fingerprint("/r/wt", &stopped));
    }

    #[test]
    fn bentos_gateway_does_not_change_the_fingerprint() {
        let without = [container("1", "wt-web-1", "running")];
        let with = [container("1", "wt-web-1", "running"), container("5", "wt-bento-gateway", "running")];
        assert_eq!(stack_fingerprint("/r/wt", &without), stack_fingerprint("/r/wt", &with));
    }

    #[test]
    fn the_cache_answers_only_while_the_fingerprint_holds() {
        let mut cache: PagesCache<Vec<ServiceUrl>> = PagesCache::default();
        let pages = vec![ServiceUrl { service: "web".into(), url: "http://localhost:1/".into() }];
        cache.put("/r/wt", "f1".into(), pages.clone());
        assert_eq!(cache.get("/r/wt", "f1"), Some(pages));
        assert_eq!(cache.get("/r/wt", "f2"), None);
        assert_eq!(cache.get("/r/other", "f1"), None);
    }

    #[test]
    fn an_answer_read_while_a_service_was_starting_is_asked_again_soon() {
        let mut cache: PagesCache<Vec<ServiceUrl>> = PagesCache::default();
        let start = Instant::now();
        cache.put_at("/r/wt", "f1".into(), vec![], Some(start));
        assert_eq!(cache.get_at("/r/wt", "f1", start), Some(vec![]));
        assert_eq!(cache.get_at("/r/wt", "f1", start + STARTING_RECHECK), None, "a service may listen by now");
        cache.put_at("/r/wt", "f1".into(), vec![], None);
        assert_eq!(cache.get_at("/r/wt", "f1", start + STARTING_RECHECK * 100), Some(vec![]), "a settled answer holds");
    }

    #[test]
    fn a_service_that_never_listens_stops_being_asked_after_a_while() {
        let mut cache: PagesCache<Vec<ServiceUrl>> = PagesCache::default();
        let start = Instant::now();
        cache.put_at("/r/wt", "f1".into(), vec![], Some(start));
        let late = start + STARTING_WINDOW;
        cache.put_at("/r/wt", "f1".into(), vec![], Some(late));
        assert_eq!(cache.get_at("/r/wt", "f1", late + STARTING_RECHECK), Some(vec![]), "a worker, not a service starting");
        cache.put_at("/r/wt", "f2".into(), vec![], Some(late));
        assert_eq!(cache.get_at("/r/wt", "f2", late + STARTING_RECHECK), None, "containers changed: asked again");
    }

    #[test]
    fn the_same_gateway_configuration_gets_the_same_tag() {
        let args = vec!["run".to_string(), "-p".into(), "127.0.0.1:1:1".into()];
        let other = vec!["run".to_string(), "-p".into(), "127.0.0.1:2:2".into()];
        assert_eq!(config_tag(&args), config_tag(&args));
        assert_ne!(config_tag(&args), config_tag(&other));
    }
}
