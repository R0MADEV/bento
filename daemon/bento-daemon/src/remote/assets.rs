//! What the phone web serves: the HTML, its stylesheets and its scripts,
//! all embedded in the binary. Separate from `mod.rs` so adding a
//! script doesn't touch the file where the server logic lives.

use std::sync::Arc;

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{Html, IntoResponse},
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
const REVIEW_PR_JS: &str = include_str!("web/review-pr.js");
const FRAMES_JS: &str = include_str!("web/frames.js");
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

/// The static routes, to hook them onto the server's router.
pub(super) fn routes() -> Router<Arc<RemoteState>> {
    Router::new()
        .route("/", get(index))
        .route("/shared.css", get(|| asset("text/css", SHARED_CSS)))
        .route("/terminal.css", get(|| asset("text/css", TERMINAL_CSS)))
        .route("/review.css", get(|| asset("text/css", REVIEW_CSS)))
        .route("/shared.js", get(|| asset("text/javascript", SHARED_JS)))
        .route("/terminal.js", get(|| asset("text/javascript", TERMINAL_JS)))
        .route("/review.js", get(|| asset("text/javascript", REVIEW_JS)))
        .route("/review-ask.js", get(|| asset("text/javascript", REVIEW_ASK_JS)))
        .route("/review-run.js", get(|| asset("text/javascript", REVIEW_RUN_JS)))
        .route("/review-pr.js", get(|| asset("text/javascript", REVIEW_PR_JS)))
        .route("/agents.js", get(|| asset("text/javascript", agents_js())))
        .route("/frames.js", get(|| asset("text/javascript", FRAMES_JS)))
        .route("/vendor/xterm.js", get(|| asset("text/javascript", XTERM_JS)))
        .route("/vendor/xterm.css", get(|| asset("text/css", XTERM_CSS)))
        .route("/vendor/xterm-addon-fit.js", get(|| asset("text/javascript", XTERM_FIT_JS)))
        .route("/vendor/xterm-addon-search.js", get(|| asset("text/javascript", XTERM_SEARCH_JS)))
}

async fn index(State(state): State<Arc<RemoteState>>, Query(auth): Query<Auth>) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Html(MOBILE_HTML).into_response()
}

// Static CSS/JS assets for the mobile web client. Unauthenticated: `index.html`
// is a compile-time `include_str!` constant with no server-side templating, so
// a `<script src>`/`<link>` tag has no way to carry the `?token=` query param.
// The content itself is non-sensitive UI code — every data-bearing route
// (`/api/*`, `/ws/*`) keeps its own `authorized()` check untouched.
async fn asset(content_type: &'static str, body: &'static str) -> impl IntoResponse {
    ([(axum::http::header::CONTENT_TYPE, content_type)], body)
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
        assert!(MOBILE_HTML.contains(r#"src="/review-pr.js""#));
        assert!(MOBILE_HTML.contains(r#"src="/review-ask.js""#));
        assert!(!MOBILE_HTML.contains("<style>"));
        assert!(!MOBILE_HTML.contains("function switchTab"));
    }

    #[test]
    fn split_assets_contain_expected_functions() {
        assert!(SHARED_JS.contains("function switchTab"));
        assert!(SHARED_JS.contains("function esc"));
        assert!(TERMINAL_JS.contains("function attach"));
        assert!(TERMINAL_JS.contains("function connect"));
        assert!(REVIEW_RUN_JS.contains("function startReview"));
        assert!(REVIEW_PR_JS.contains("function loadPRs"));
        assert!(REVIEW_ASK_JS.contains("function sendAsk"));
        assert!(REVIEW_JS.contains("function renderReviewHistory"));
        assert!(SHARED_CSS.contains("#tabbar"));
        assert!(TERMINAL_CSS.contains("#tcon"));
        assert!(REVIEW_CSS.contains("#rv-output"));
    }
}
