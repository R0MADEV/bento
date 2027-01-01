//! Finding a service's spec on its own: the addresses frameworks serve it at,
//! tried one after the other.

use super::ApiSpec;

/// Where frameworks serve their spec, the most common first: FastAPI and most
/// generators, Swagger, Spring, API Platform, Nelmio, ASP.NET, Express.
pub const CANDIDATES: [&str; 11] = [
    "/openapi.json",
    "/swagger.json",
    "/v3/api-docs",
    "/api/docs.json",
    "/api/doc.json",
    "/api/openapi.json",
    "/api/swagger.json",
    "/swagger/v1/swagger.json",
    "/api-docs",
    "/docs/openapi.json",
    "/api/v1/openapi.json",
];

/// The addresses tried for the service at `service_url`: under its page's
/// own path first (`/aps/openapi.json`) when it has one, then under its root.
pub fn candidates(service_url: &str) -> Vec<String> {
    let base = crate::http_envs::base_of(service_url);
    let own_path = service_url[base.len()..].split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    let mut roots = Vec::new();
    if !own_path.is_empty() {
        roots.push(format!("{base}{own_path}"));
    }
    roots.push(base);
    let mut tried = Vec::with_capacity(roots.len() * CANDIDATES.len());
    for root in &roots {
        for candidate in CANDIDATES {
            tried.push(format!("{root}{candidate}"));
        }
    }
    tried
}

/// Whether `text` is an OpenAPI or Swagger spec: JSON naming its version,
/// with paths. A page or an error answered where one was looked for is not.
fn spec_in(text: &str) -> Option<serde_json::Value> {
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let names_version = value.get("openapi").is_some() || value.get("swagger").is_some();
    let has_paths = value.get("paths").is_some_and(serde_json::Value::is_object);
    (names_version && has_paths).then_some(value)
}

/// The first spec among `service_url`'s candidates, read with `fetch`.
pub fn discover_with(service_url: &str, fetch: impl Fn(&str) -> Option<String>) -> Option<ApiSpec> {
    for url in candidates(service_url) {
        let Some(text) = fetch(&url) else { continue };
        let Some(spec) = spec_in(&text) else { continue };
        return Some(super::parse(&spec, &url));
    }
    None
}

/// The spec the service at `service_url` serves, if any.
pub fn discover(service_url: &str) -> Option<ApiSpec> {
    discover_with(service_url, fetch)
}

/// The spec at `spec_url`, or why it could not be read.
pub fn import(spec_url: &str) -> Result<ApiSpec, String> {
    let text = fetch(spec_url).ok_or_else(|| format!("{spec_url} did not answer"))?;
    let spec = spec_in(&text).ok_or_else(|| format!("{spec_url} is not an OpenAPI or Swagger spec in JSON"))?;
    Ok(super::parse(&spec, spec_url))
}

/// How long one address is waited for. A dev server's first request can be
/// slow (a PHP app warming its cache took over 3 s); addresses it does not
/// serve answer 404 at once, so only a real spec is waited for this long.
const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// The body `url` answers with a success. Its own thread, so a blocking
/// client never runs inside the daemon's async runtime. A service on this
/// machine may use a certificate of its own, which is accepted; another
/// host's must be valid.
fn fetch(url: &str) -> Option<String> {
    let url = url.to_string();
    let reading = std::thread::spawn(move || {
        let client = reqwest::blocking::Client::builder()
            .timeout(FETCH_TIMEOUT)
            .danger_accept_invalid_certs(is_this_machine(&url))
            .build()
            .ok()?;
        let response = client.get(&url).header("Accept", "application/json").send().ok()?;
        if !response.status().is_success() {
            return None;
        }
        response.text().ok()
    });
    reading.join().ok().flatten()
}

/// Whether `url` is a service on this machine, which may use a certificate of its own.
pub(crate) fn is_this_machine(url: &str) -> bool {
    let base = crate::http_envs::base_of(url);
    let host = base.split_once("://").map(|(_, host)| host).unwrap_or("");
    let name = host.rsplit_once(':').map(|(name, _)| name).unwrap_or(host);
    matches!(name, "localhost" | "127.0.0.1" | "[::1]") || name.ends_with(".localhost")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SPEC: &str = r#"{ "openapi": "3.0.0", "info": { "title": "APS" }, "paths": { "/users": { "get": {} } } }"#;

    #[test]
    fn a_service_at_its_root_tries_each_address_under_it() {
        let tried = candidates("https://localhost:20223");
        assert_eq!(tried.len(), CANDIDATES.len());
        assert_eq!(tried[0], "https://localhost:20223/openapi.json");
        assert_eq!(tried[3], "https://localhost:20223/api/docs.json");
    }

    #[test]
    fn a_service_under_a_path_tries_there_first_then_at_its_root() {
        let tried = candidates("http://localhost:20225/aps/");
        assert_eq!(tried.len(), 2 * CANDIDATES.len());
        assert_eq!(tried[0], "http://localhost:20225/aps/openapi.json");
        assert_eq!(tried[CANDIDATES.len()], "http://localhost:20225/openapi.json");
    }

    #[test]
    fn the_first_address_answering_a_spec_is_the_one() {
        let found = discover_with("http://localhost:8000", |url| match url {
            // An HTML page where a spec was looked for is no spec.
            "http://localhost:8000/openapi.json" => Some("<html>not found</html>".into()),
            "http://localhost:8000/swagger.json" => Some(r#"{ "error": "nope" }"#.into()),
            "http://localhost:8000/api/docs.json" => Some(SPEC.into()),
            _ => None,
        });
        let spec = found.expect("found");
        assert_eq!(spec.title, "APS");
        assert_eq!(spec.spec_url, "http://localhost:8000/api/docs.json");
        assert_eq!(spec.endpoints[0].path, "/users");
    }

    #[test]
    fn only_a_service_on_this_machine_may_use_a_certificate_of_its_own() {
        assert!(is_this_machine("https://localhost:20223/openapi.json"));
        assert!(is_this_machine("https://127.0.0.1:8443"));
        assert!(is_this_machine("https://[::1]:8443/x"));
        assert!(is_this_machine("https://aps.localhost/api"));
        assert!(!is_this_machine("https://api.example.com/openapi.json"));
        assert!(!is_this_machine("https://localhost.example.com"));
    }

    #[test]
    fn a_service_serving_no_spec_has_none() {
        assert!(discover_with("http://localhost:8000", |_| None).is_none());
    }
}
