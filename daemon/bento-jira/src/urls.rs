//! Where an account's REST API and its issues live, and how it signs in.

use base64::Engine;

/// The site without trailing slashes.
pub fn normalize_site(site: &str) -> &str {
    site.trim_end_matches('/')
}

/// The issue's page on the site.
pub fn browse_url(site: &str, key: &str) -> String {
    format!("{}/browse/{key}", normalize_site(site))
}

/// A REST URL. `path` carries the API version ("api/3/search/jql",
/// "api/2/issue"): Jira Cloud mixes v3 (the new search) and v2 (plain-text
/// descriptions).
pub fn api_url(site: &str, path: &str) -> String {
    format!("{}/rest/{path}", normalize_site(site))
}

/// Jira Cloud's auth: HTTP Basic with the account's email and an API token
/// (id.atlassian.com → Security → API tokens).
pub fn basic_auth(email: &str, token: &str) -> String {
    format!("Basic {}", base64::engine::general_purpose::STANDARD.encode(format!("{email}:{token}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_site_loses_its_trailing_slashes() {
        assert_eq!(normalize_site("https://x.atlassian.net/"), "https://x.atlassian.net");
        assert_eq!(normalize_site("https://x.atlassian.net"), "https://x.atlassian.net");
    }

    #[test]
    fn it_builds_the_browse_and_api_urls() {
        assert_eq!(browse_url("https://x.atlassian.net/", "ABC-1"), "https://x.atlassian.net/browse/ABC-1");
        assert_eq!(api_url("https://x.atlassian.net", "api/3/search/jql"), "https://x.atlassian.net/rest/api/3/search/jql");
        assert_eq!(api_url("https://x.atlassian.net/", "api/2/issue"), "https://x.atlassian.net/rest/api/2/issue");
    }

    #[test]
    fn it_signs_in_with_email_and_token() {
        assert_eq!(basic_auth("a", "b"), "Basic YTpi");
    }
}
