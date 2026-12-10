//! `/api/review/file_filter`: which of a review's files a filter shows and
//! every filter's count, by the rule the desktop and the CLI filter with
//! (`bento_review::file_filter`). The page used to keep its own copy.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use bento_review::file_filter::{filter, FileFilter, FilterFile};
use std::sync::Arc;

use super::super::{authorized, Auth, RemoteState};

#[derive(serde::Deserialize)]
pub struct FilterBody {
    pub files: Vec<FilterFile>,
    #[serde(default)]
    pub filter: FileFilter,
    /// What was typed in the search box; none finds every file.
    #[serde(default)]
    pub search: String,
}

pub async fn file_filter_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Json(body): Json<FilterBody>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(filter(&body.files, body.filter, &body.search)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::PtyManager;

    fn state() -> Arc<RemoteState> {
        Arc::new(RemoteState { manager: PtyManager::default(), token: "secret".into() })
    }

    async fn call(token: Option<&str>, body: serde_json::Value) -> (StatusCode, serde_json::Value) {
        let auth = Auth { token: token.map(String::from) };
        let body: FilterBody = serde_json::from_value(body).expect("body");
        let response = file_filter_handler(State(state()), Query(auth), Json(body)).await.into_response();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    #[tokio::test]
    async fn the_page_gets_the_files_a_filter_shows_and_the_counts() {
        let files = serde_json::json!([{ "status": "A" }, { "status": "R100" }, { "status": "D" }]);
        let (status, answer) = call(Some("secret"), serde_json::json!({ "files": files, "filter": "M" })).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(answer["shown"], serde_json::json!([1]), "a rename is a modification");
        assert_eq!(answer["counts"]["all"], 3);
    }

    #[tokio::test]
    async fn the_page_searches_through_the_daemon_too() {
        let files = serde_json::json!([{ "status": "A", "path": "src/a.rs" }, { "status": "A", "path": "docs/b.md" }]);
        let (_, answer) = call(Some("secret"), serde_json::json!({ "files": files, "search": "SRC" })).await;
        assert_eq!(answer["shown"], serde_json::json!([0]));
        assert_eq!(answer["counts"]["all"], 1, "counted over what the search finds");
    }

    #[tokio::test]
    async fn without_the_token_it_is_refused() {
        let (status, _) = call(None, serde_json::json!({ "files": [] })).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
