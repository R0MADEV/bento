//! `/api/review/file_tree`: a review's files grouped by folder, by the rule
//! the desktop and the CLI group with (`bento_review::file_tree`). The page
//! used to keep its own copy.

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use std::sync::Arc;

use super::super::{authorized, Auth, RemoteState};

#[derive(serde::Deserialize)]
pub struct TreeBody {
    pub paths: Vec<String>,
}

pub async fn file_tree_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    Json(body): Json<TreeBody>,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(bento_review::file_tree::tree(&body.paths)).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::PtyManager;

    async fn call(token: Option<&str>, paths: &[&str]) -> (StatusCode, serde_json::Value) {
        let state = Arc::new(RemoteState { manager: PtyManager::default(), token: "secret".into() });
        let auth = Auth { token: token.map(String::from) };
        let body = TreeBody { paths: paths.iter().map(|p| p.to_string()).collect() };
        let response = file_tree_handler(State(state), Query(auth), Json(body)).await.into_response();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    #[tokio::test]
    async fn the_page_gets_the_files_grouped_by_folder() {
        let (status, answer) = call(Some("secret"), &["src/a.rs", "README.md"]).await;
        assert_eq!(status, StatusCode::OK);
        let expected = serde_json::json!([
            { "kind": "file", "index": 1 },
            { "kind": "dir", "name": "src" },
            { "kind": "file", "index": 0 },
        ]);
        assert_eq!(answer, expected);
    }

    #[tokio::test]
    async fn without_the_token_it_is_refused() {
        let (status, _) = call(None, &[]).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }
}
