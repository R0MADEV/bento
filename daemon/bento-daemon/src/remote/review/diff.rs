//! `/api/review/diff/split`: a patch the page already has, in the two-column
//! rows every client draws from (`bento_review::diff_lines`).

use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{IntoResponse, Json},
};
use bento_review::diff_lines::{diff_lines, split_rows};
use std::sync::Arc;

use super::super::{authorized, Auth, RemoteState};

pub async fn diff_split_handler(
    State(state): State<Arc<RemoteState>>,
    Query(auth): Query<Auth>,
    patch: String,
) -> impl IntoResponse {
    if !authorized(&state, &auth) {
        return (StatusCode::UNAUTHORIZED, "unauthorized").into_response();
    }
    Json(split_rows(diff_lines(&patch))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bento_core::PtyManager;

    fn state() -> Arc<RemoteState> {
        Arc::new(RemoteState { manager: PtyManager::default(), token: "secret".into() })
    }

    async fn call(token: Option<&str>, patch: &str) -> (StatusCode, serde_json::Value) {
        let auth = Auth { token: token.map(String::from) };
        let response = diff_split_handler(State(state()), Query(auth), patch.to_string()).await.into_response();
        let status = response.status();
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("body");
        (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
    }

    #[tokio::test]
    async fn without_the_token_it_refuses() {
        let (status, _) = call(Some("wrong"), "@@ -1 +1 @@\n-a\n+b\n").await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn it_answers_the_shared_split_rows() {
        let patch = "diff --git a/x.ts b/x.ts\n@@ -1 +1 @@\n-a\n+b\n";
        let (status, rows) = call(Some("secret"), patch).await;
        assert_eq!(status, StatusCode::OK);
        let expected = serde_json::to_value(bento_review::diff_lines::split_rows(bento_review::diff_lines::diff_lines(patch))).expect("json");
        assert_eq!(rows, expected);
        assert_eq!(rows[2]["right"]["newNo"], 1, "camelCase, as the pages read it");
    }
}
