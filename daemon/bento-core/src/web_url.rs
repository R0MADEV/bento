//! What an address typed in Bento's browser opens: local servers are plain
//! http, everything else https, by the same rule that trusts a local
//! server's certificate (`local_host`). Every client asks this, none decides.

/// The URL `input` opens, given whether a host is this machine.
pub fn normalize_with(input: &str, is_local: impl Fn(&str) -> bool) -> String {
    let typed = input.trim();
    let has_scheme = SCHEMES.iter().any(|scheme| typed.starts_with(scheme));
    if has_scheme {
        return typed.to_string();
    }
    if is_local(host_of(typed)) {
        return format!("{HTTP}{typed}");
    }
    format!("{HTTPS}{typed}")
}

const HTTP: &str = "http://";
const HTTPS: &str = "https://";
const SCHEMES: [&str; 2] = [HTTP, HTTPS];

/// The host of an address without its scheme: `[::1]` of `[::1]:8080/x`,
/// `aps.localhost` of `aps.localhost:443/aps`.
pub fn host_of(address: &str) -> &str {
    let place = address.split(['/', '?', '#']).next().unwrap_or(address);
    let bracketed = place.starts_with('[');
    if bracketed {
        let Some(end) = place.find(']') else { return place };
        return &place[..=end];
    }
    place.split(':').next().unwrap_or(place)
}

/// The URL `input` opens.
pub fn normalize(input: &str) -> String {
    normalize_with(input, crate::local_host::is_local_host)
}

/// The URL to act on: the page loaded, else what is typed, opened as typed.
pub fn target(loaded: &str, typed: &str) -> String {
    if !loaded.is_empty() {
        return loaded.to_string();
    }
    if typed.trim().is_empty() {
        return String::new();
    }
    normalize(typed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn local(host: &str) -> bool {
        crate::local_host::is_local_host_in(host, "127.0.0.1 dev.irontec\n")
    }

    #[test]
    fn a_url_with_its_scheme_is_kept() {
        assert_eq!(normalize_with("https://example.com", local), "https://example.com");
        assert_eq!(normalize_with("http://localhost:3000", local), "http://localhost:3000");
    }

    #[test]
    fn a_local_address_without_a_scheme_is_plain_http() {
        assert_eq!(normalize_with("localhost:20225", local), "http://localhost:20225");
        assert_eq!(normalize_with("127.0.0.1:8080/aps", local), "http://127.0.0.1:8080/aps");
        assert_eq!(normalize_with("aps.localhost/aps", local), "http://aps.localhost/aps");
        assert_eq!(normalize_with("[::1]:8080", local), "http://[::1]:8080");
        assert_eq!(normalize_with("dev.irontec/x", local), "http://dev.irontec/x", "a name hosts points here");
    }

    #[test]
    fn anything_else_is_https_and_typing_space_is_trimmed() {
        assert_eq!(normalize_with("example.com", local), "https://example.com");
        assert_eq!(normalize_with("  example.com  ", local), "https://example.com");
        assert_eq!(normalize_with("github.com/user/repo", local), "https://github.com/user/repo");
    }
}
