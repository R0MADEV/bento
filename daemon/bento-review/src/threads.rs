//! A PR's conversations: the ones GitHub knows how to mark resolved.
//!
//! Resolving is GitHub's business —there's one mark per thread the whole team
//! sees—, not a note each client keeps on its own. And it goes through
//! GraphQL, which is where they're resolved: the REST comments API doesn't
//! have that mark.

use serde_json::Value;

use crate::vcs::gh_cmd;

/// A PR's review threads, as GitHub gives them: with their id, whether they're
/// resolved and which line they're on. Really resolving is GitHub's business
/// —there's one mark per thread the whole team sees—, not a local note of each
/// client.
pub fn review_threads(cwd: &str, pr: u64) -> Result<Value, String> {
    let (owner, name) = owner_and_repo(cwd)?;
    let query = "query($owner:String!,$name:String!,$pr:Int!){\
        repository(owner:$owner,name:$name){pullRequest(number:$pr){\
        reviewThreads(first:100){nodes{id isResolved path line \
        comments(first:100){nodes{databaseId}}}}}}}";
    let out = gh_cmd(cwd, &[
        "api", "graphql", "-f", &format!("query={query}"),
        "-F", &format!("owner={owner}"), "-F", &format!("name={name}"),
        "-F", &format!("pr={pr}"),
        "--jq", ".data.repository.pullRequest.reviewThreads.nodes",
    ])?;
    serde_json::from_str(&out).map_err(|e| e.to_string())
}

/// Marks a thread as resolved, or reopens it.
pub fn set_thread_resolved(cwd: &str, thread: &str, resolved: bool) -> Result<(), String> {
    if !is_thread_id(thread) {
        return Err(format!("id de hilo no válido: {thread}"));
    }
    let field = match resolved {
        true => "resolveReviewThread",
        false => "unresolveReviewThread",
    };
    let query = format!(
        "mutation($id:ID!){{{field}(input:{{threadId:$id}}){{thread{{id isResolved}}}}}}"
    );
    gh_cmd(cwd, &["api", "graphql", "-f", &format!("query={query}"), "-F", &format!("id={thread}")])
        .map(|_| ())
}

/// A thread's id is opaque and only travels back: it's checked before
/// putting it into a query, as with branches.
fn is_thread_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 100 && id.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-')
}

/// The repository's `owner` and `name`, which GraphQL asks for separately —the
/// `{owner}/{repo}` that `gh api` substitutes only works in REST routes.
fn owner_and_repo(cwd: &str) -> Result<(String, String), String> {
    let raw = gh_cmd(cwd, &["repo", "view", "--json", "owner,name", "--jq", ".owner.login + \"/\" + .name"])?;
    raw.trim()
        .split_once('/')
        .map(|(owner, name)| (owner.to_string(), name.to_string()))
        .ok_or_else(|| format!("no se pudo leer el repositorio: {raw}"))
}

/// The thread a comment belongs to, by the id clients already
/// know: GitHub resolves threads, not individual comments.
pub fn thread_of(threads: &Value, comment: u64) -> Option<String> {
    for thread in threads.as_array()? {
        if !comment_ids(thread).contains(&comment) {
            continue;
        }
        let Some(id) = thread.get("id").and_then(Value::as_str) else { continue };
        return Some(id.to_string());
    }
    None
}

/// The comments whose thread GitHub marks resolved, by the id every client
/// knows them by: the whole team sees it, unlike a mark of each client's.
pub fn resolved_comment_ids(threads: &Value) -> Vec<u64> {
    let threads = threads.as_array().map(Vec::as_slice).unwrap_or_default();
    let mut ids = Vec::new();
    for thread in threads {
        let is_resolved = thread.get("isResolved").and_then(Value::as_bool) == Some(true);
        if !is_resolved {
            continue;
        }
        ids.extend(comment_ids(thread));
    }
    ids
}

/// The ids of a thread's comments.
fn comment_ids(thread: &Value) -> Vec<u64> {
    let nodes = thread.get("comments").and_then(|c| c.get("nodes")).and_then(Value::as_array);
    nodes.map(Vec::as_slice).unwrap_or_default().iter().filter_map(|c| c.get("databaseId").and_then(Value::as_u64)).collect()
}


#[cfg(test)]
mod tests {
    #[test]
    fn the_comments_of_a_resolved_thread_are_resolved_and_no_others() {
        let threads = serde_json::json!([
            { "id": "T1", "isResolved": true, "comments": { "nodes": [{ "databaseId": 1 }, { "databaseId": 2 }] } },
            { "id": "T2", "isResolved": false, "comments": { "nodes": [{ "databaseId": 3 }] } },
        ]);
        assert_eq!(super::resolved_comment_ids(&threads), [1, 2]);
        assert!(super::resolved_comment_ids(&serde_json::Value::Null).is_empty());
    }

    #[test]
    fn a_comment_leads_to_the_thread_it_belongs_to() {
        // GitHub resolves threads, not individual comments, and clients only
        // know the comment's id.
        let threads = serde_json::json!([
            {"id": "PRRT_uno", "comments": {"nodes": [{"databaseId": 1}, {"databaseId": 2}]}},
            {"id": "PRRT_dos", "comments": {"nodes": [{"databaseId": 7}]}},
        ]);

        assert_eq!(super::thread_of(&threads, 7).as_deref(), Some("PRRT_dos"));
        assert_eq!(super::thread_of(&threads, 2).as_deref(), Some("PRRT_uno"), "también los de respuesta");
        assert_eq!(super::thread_of(&threads, 99), None);
    }

    #[test]
    fn a_thread_id_that_is_not_one_never_reaches_the_query() {
        assert!(super::is_thread_id("PRRT_kwDOTDL-abc123"));
        assert!(!super::is_thread_id(""));
        assert!(!super::is_thread_id("x\"}) { evil"));
    }
}
