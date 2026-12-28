//! What the phone web serves: the HTML, its stylesheets and its scripts,
//! all embedded in the binary. Separate from `mod.rs` so adding a
//! script doesn't touch the file where the server logic lives.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::{
    extract::{Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::get,
    Router,
};

use super::{authorized, Auth, RemoteState};

const MOBILE_HTML: &str = include_str!("web/index.html");
const SHARED_CSS: &str = include_str!("web/shared.css");
const TERMINAL_CSS: &str = include_str!("web/terminal.css");
const REVIEW_CSS: &str = include_str!("web/review.css");
const SHARED_JS: &str = include_str!("web/shared.js");
const TERMINAL_JS: &str = include_str!("web/terminal.js");
const REVIEW_JS: &str = include_str!("web/review.js");
const REVIEW_ASK_JS: &str = include_str!("web/review-ask.js");
const REVIEW_RUN_JS: &str = include_str!("web/review-run.js");
const REVIEW_RUNS_JS: &str = include_str!("web/review-runs.js");
const REVIEW_PR_JS: &str = include_str!("web/review-pr.js");
const REVIEW_REPORT_JS: &str = include_str!("web/review-report.js");
const REVIEW_TARGETS_JS: &str = include_str!("web/review-targets.js");
const REVIEW_PROJECT_JS: &str = include_str!("web/review-project.js");
const FRAMES_JS: &str = include_str!("web/frames.js");
const TEXT_SIZE_JS: &str = include_str!("web/text-size.js");
// xterm, served from here: from a CDN a phone without internet (on the same
// Wi-Fi as the Mac) had no terminal at all. The versions the desktop uses.
const XTERM_JS: &str = include_str!("web/vendor/xterm.js");
const XTERM_CSS: &str = include_str!("web/vendor/xterm.css");
const XTERM_FIT_JS: &str = include_str!("web/vendor/xterm-addon-fit.js");
const XTERM_SEARCH_JS: &str = include_str!("web/vendor/xterm-addon-search.js");

/// The agent list, generated from `bento_review::agents` instead of
/// written out again in the phone bundle. Built only once.
fn agents_js() -> &'static str {
    static AGENTS_JS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    AGENTS_JS.get_or_init(|| {
        let agents = serde_json::to_string(&bento_review::agents::AGENTS).unwrap_or_else(|_| "[]".into());
        format!("window.BENTO_AGENTS={agents};\n")
    })
}

/// Every asset the page loads, by the path it is asked for.
const ASSET_PATHS: [&str; 20] = [
    "/shared.css",
    "/terminal.css",
    "/review.css",
    "/shared.js",
    "/terminal.js",
    "/review.js",
    "/review-ask.js",
    "/review-run.js",
    "/review-runs.js",
    "/review-pr.js",
    "/review-report.js",
    "/review-targets.js",
    "/review-project.js",
    "/agents.js",
    "/frames.js",
    "/text-size.js",
    "/vendor/xterm.js",
    "/vendor/xterm.css",
    "/vendor/xterm-addon-fit.js",
    "/vendor/xterm-addon-search.js",
];

/// The content type and body of the asset at `path`.
fn asset_of(path: &str) -> Option<(&'static str, &'static str)> {
    let found = match path {
        "/shared.css" => ("text/css", SHARED_CSS),
        "/terminal.css" => ("text/css", TERMINAL_CSS),
        "/review.css" => ("text/css", REVIEW_CSS),
        "/shared.js" => ("text/javascript", SHARED_JS),
        "/terminal.js" => ("text/javascript", TERMINAL_JS),
        "/review.js" => ("text/javascript", REVIEW_JS),
        "/review-ask.js" => ("text/javascript", REVIEW_ASK_JS),
        "/review-run.js" => ("text/javascript", REVIEW_RUN_JS),
        "/review-runs.js" => ("text/javascript", REVIEW_RUNS_JS),
        "/review-pr.js" => ("text/javascript", REVIEW_PR_JS),
        "/review-report.js" => ("text/javascript", REVIEW_REPORT_JS),
        "/review-targets.js" => ("text/javascript", REVIEW_TARGETS_JS),
        "/review-project.js" => ("text/javascript", REVIEW_PROJECT_JS),
        "/agents.js" => ("text/javascript", agents_js()),
        "/frames.js" => ("text/javascript", FRAMES_JS),
        "/text-size.js" => ("text/javascript", TEXT_SIZE_JS),
        "/vendor/xterm.js" => ("text/javascript", XTERM_JS),
        "/vendor/xterm.css" => ("text/css", XTERM_CSS),
        "/vendor/xterm-addon-fit.js" => ("text/javascript", XTERM_FIT_JS),
        "/vendor/xterm-addon-search.js" => ("text/javascript", XTERM_SEARCH_JS),
        _ => return None,
    };
    Some(found)
}

/// A short hash of `parts` (FNV-1a): what names one build's assets.
fn version_of(parts: &[&str]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mix = |hash: u64, byte: u8| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3);
    for part in parts {
        for byte in part.bytes() {
            hash = mix(hash, byte);
        }
        // Between parts, so "ab"+"c" and "a"+"bc" differ.
        hash = mix(hash, 0);
    }
    format!("{hash:016x}")
}

/// This build's assets, named by their content: a daemon upgraded in place
/// serves new names, so a phone never runs a stale script it kept.
fn version() -> &'static str {
    static VERSION: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    VERSION.get_or_init(|| {
        let mut bodies = Vec::new();
        for path in ASSET_PATHS {
            if let Some((_, body)) = asset_of(path) {
                bodies.push(body);
            }
        }
        version_of(&bodies)
    })
}

/// The page, with every asset asked for at this build's version.
fn rendered_index() -> &'static str {
    static PAGE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    PAGE.get_or_init(|| {
        let mut page = MOBILE_HTML.to_string();
        for path in ASSET_PATHS {
            page = page.replace(&format!("\"{path}\""), &format!("\"{path}?v={}\"", version()));
        }
        page
    })
}

/// The static routes, to hook them onto the server's router.
pub(super) fn routes() -> Router<Arc<RemoteState>> {
    let mut router = Router::new().route("/", get(index));
    for path in ASSET_PATHS {
        router = router.route(path, get(move |headers: HeaderMap| async move { serve(path, &headers) }));
    }
    router
}

async fn index(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    page_response()
}

/// The page is asked for again each time: it names the versions.
fn page_response() -> Response {
    ([(header::CACHE_CONTROL, "no-cache")], Html(rendered_index())).into_response()
}

/// Asked for by a versioned name, so the phone may keep it for good.
const KEEP_FOR_GOOD: &str = "public, max-age=31536000, immutable";

// Static CSS/JS assets for the mobile web client. Unauthenticated: a
// `<script src>`/`<link>` tag has no way to carry the `?token=` query param.
// The content itself is non-sensitive UI code — every data-bearing route
// (`/api/*`, `/ws/*`) keeps its own `authorized()` check untouched.
fn serve(path: &'static str, headers: &HeaderMap) -> Response {
    let Some((content_type, body)) = asset_of(path) else { return StatusCode::NOT_FOUND.into_response() };
    let takes_gzip = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.contains("gzip"));
    if !takes_gzip {
        return ([(header::CONTENT_TYPE, content_type), (header::CACHE_CONTROL, KEEP_FOR_GOOD)], body).into_response();
    }
    let compressed = gzipped(path, body);
    let headers = [
        (header::CONTENT_TYPE, content_type),
        (header::CACHE_CONTROL, KEEP_FOR_GOOD),
        (header::CONTENT_ENCODING, "gzip"),
        (header::VARY, "Accept-Encoding"),
    ];
    (headers, compressed.as_ref().clone()).into_response()
}

/// Each asset compressed, by its path.
type Compressed = Mutex<HashMap<&'static str, Arc<Vec<u8>>>>;

/// `body` compressed, once per asset.
fn gzipped(path: &'static str, body: &str) -> Arc<Vec<u8>> {
    static COMPRESSED: std::sync::OnceLock<Compressed> = std::sync::OnceLock::new();
    let cache = COMPRESSED.get_or_init(Mutex::default);
    if let Some(done) = cache.lock().unwrap().get(path) {
        return done.clone();
    }
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    let _ = std::io::Write::write_all(&mut encoder, body.as_bytes());
    let done = Arc::new(encoder.finish().unwrap_or_default());
    cache.lock().unwrap().insert(path, done.clone());
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_agent_list_is_served_from_the_catalog_and_not_written_again() {
        let served = agents_js();
        for agent in bento_review::agents::AGENTS {
            assert!(served.contains(agent.id), "falta {} en /agents.js", agent.id);
            assert!(served.contains(agent.label), "falta la etiqueta de {}", agent.id);
        }
        assert!(served.starts_with("window.BENTO_AGENTS="));

        // The phone bundle can no longer have its own list: that's what made
        // them drift apart.
        assert!(MOBILE_HTML.contains(r#"src="/agents.js""#));
        for agent in bento_review::agents::AGENTS {
            assert!(
                !MOBILE_HTML.contains(&format!("<option value=\"{}\"", agent.id)),
                "{} sigue escrito a mano en el HTML",
                agent.id
            );
        }
        assert!(!REVIEW_RUN_JS.contains("const AGENT_LABELS={claude:"));
    }

    /// xterm came from unpkg: a slow first load on a phone's network, and no
    /// terminal at all without internet, even on the same Wi-Fi as the Mac.
    #[test]
    fn the_terminal_library_is_served_by_the_daemon_itself() {
        assert!(!MOBILE_HTML.contains("unpkg.com"));
        assert!(MOBILE_HTML.contains(r#"src="/vendor/xterm.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/vendor/xterm-addon-fit.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/vendor/xterm-addon-search.js""#));
        assert!(MOBILE_HTML.contains(r#"href="/vendor/xterm.css""#));
        assert!(MOBILE_HTML.contains(r#"src="/frames.js""#));
    }

    #[test]
    fn mobile_html_references_split_assets() {
        assert!(MOBILE_HTML.contains(r#"href="/shared.css""#));
        assert!(MOBILE_HTML.contains(r#"href="/terminal.css""#));
        assert!(MOBILE_HTML.contains(r#"href="/review.css""#));
        assert!(MOBILE_HTML.contains(r#"src="/shared.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/terminal.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-run.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-runs.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-report.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-targets.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-project.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-pr.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-ask.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/text-size.js""#));
        assert!(!MOBILE_HTML.contains("<style>"));
        assert!(!MOBILE_HTML.contains("function switchTab"));
    }

    /// The phone downloaded every script and stylesheet again on each open,
    /// uncompressed: about 420 KB before the terminal list showed.
    #[test]
    fn the_page_asks_for_each_asset_at_this_build_s_version() {
        let page = rendered_index();
        let version = version();
        assert!(version.len() >= 8, "version {version}");
        for path in ASSET_PATHS {
            let tag = format!("{path}?v={version}\"");
            let is_referenced = MOBILE_HTML.contains(&format!("\"{path}\""));
            if is_referenced {
                assert!(page.contains(&tag), "{path} is asked for without the version");
            }
        }
        assert!(page.contains(&format!("/vendor/xterm.js?v={version}\"")));
        assert!(!page.contains("src=\"/vendor/xterm.js\""));
    }

    #[test]
    fn a_different_build_has_a_different_version() {
        assert_ne!(version_of(&["a", "b"]), version_of(&["a", "c"]));
        assert_eq!(version_of(&["a", "b"]), version_of(&["a", "b"]));
    }

    /// xterm in <head> held the first paint until it was downloaded and run.
    #[test]
    fn every_script_waits_for_the_page_and_keeps_its_order() {
        let mut scripts = 0;
        for line in MOBILE_HTML.lines() {
            if !line.contains("<script") {
                continue;
            }
            scripts += 1;
            assert!(line.contains(" defer"), "not deferred: {line}");
        }
        assert!(scripts >= 10);
    }

    async fn body_of(response: axum::response::Response) -> Vec<u8> {
        axum::body::to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec()
    }

    #[tokio::test]
    async fn an_asset_is_kept_by_the_phone_and_sent_compressed_when_it_can_take_it() {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert(axum::http::header::ACCEPT_ENCODING, "gzip, deflate, br".parse().unwrap());
        let response = serve("/vendor/xterm.js", &headers);
        let cache = response.headers().get(axum::http::header::CACHE_CONTROL).unwrap().to_str().unwrap().to_string();
        assert!(cache.contains("immutable"), "{cache}");
        assert_eq!(response.headers().get(axum::http::header::CONTENT_ENCODING).unwrap(), "gzip");
        let compressed = body_of(response).await;
        assert!(compressed.len() < XTERM_JS.len() / 2);
        let mut plain = String::new();
        std::io::Read::read_to_string(&mut flate2::read::GzDecoder::new(&compressed[..]), &mut plain).unwrap();
        assert_eq!(plain, XTERM_JS);
    }

    #[tokio::test]
    async fn an_asset_goes_plain_to_a_client_that_cannot_decompress() {
        let response = serve("/terminal.js", &axum::http::HeaderMap::new());
        assert!(response.headers().get(axum::http::header::CONTENT_ENCODING).is_none());
        assert_eq!(body_of(response).await, TERMINAL_JS.as_bytes());
    }

    /// The page itself is asked again each time: it is what names the
    /// versions, so a daemon upgrade is picked up at once.
    #[test]
    fn the_page_is_never_kept() {
        let response = page_response();
        let cache = response.headers().get(axum::http::header::CACHE_CONTROL).unwrap().to_str().unwrap().to_string();
        assert!(cache.contains("no-cache"), "{cache}");
    }

    #[test]
    fn split_assets_contain_expected_functions() {
        assert!(SHARED_JS.contains("function switchTab"));
        assert!(SHARED_JS.contains("function esc"));
        assert!(TERMINAL_JS.contains("function attach"));
        assert!(TERMINAL_JS.contains("function connect"));
        assert!(REVIEW_RUN_JS.contains("function selectedAgents"));
        assert!(REVIEW_RUNS_JS.contains("function startReview"));
        assert!(REVIEW_RUNS_JS.contains("function followRun"));
        assert!(REVIEW_PR_JS.contains("function loadPRs"));
        let report = asset_of("/review-report.js").map(|(_, body)| body).unwrap_or_default();
        assert!(report.contains("function showReviewReport"));
        let targets = asset_of("/review-targets.js").map(|(_, body)| body).unwrap_or_default();
        assert!(targets.contains("function loadTargets"));
        let project = asset_of("/review-project.js").map(|(_, body)| body).unwrap_or_default();
        assert!(project.contains("function onProjectChange"));
        let text_size = asset_of("/text-size.js").map(|(_, body)| body).unwrap_or_default();
        assert!(text_size.contains("function mountTextSizes"));
        assert!(REVIEW_ASK_JS.contains("function sendAsk"));
        assert!(REVIEW_JS.contains("function renderReviewHistory"));
        assert!(SHARED_CSS.contains("#tabbar"));
        assert!(TERMINAL_CSS.contains("#tcon"));
        assert!(REVIEW_CSS.contains("#rv-output"));
    }
}
