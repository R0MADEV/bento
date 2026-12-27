//! The Jira REST calls every client makes, bound to one account. What goes in
//! each request and what its answer means is decided here.

use serde::Serialize;
use serde_json::{json, Value};

use crate::account::Account;
use crate::board::{self, AgileBoard, AgileColumn, BoardCategory};
use crate::bulk::parse_bulk;
use crate::detail::{self, Comment, IssueDetail};
use crate::issue::{parse_issues, text, Issue};
use crate::transition::{self, Transition};
use crate::urls::{api_url, basic_auth, browse_url, normalize_site};

const LIST_FIELDS: [&str; 4] = ["summary", "status", "issuetype", "assignee"];
const DETAIL_FIELDS: &str = "description,attachment,assignee,reporter,priority,customfield_10020,fixVersions,timeoriginalestimate,issuetype,parent,subtasks,issuelinks";
/// How much of an error answer goes into the message.
const ERROR_BODY_CHARS: usize = 300;

/// Issues assigned to me that aren't done yet, most recently updated first.
pub const MY_OPEN_ISSUES: &str = "assignee = currentUser() AND statusCategory != Done ORDER BY updated DESC";

/// The query a client asked for, or — none or a blank one — the account's own
/// open issues, so no client keeps a copy of that query.
pub fn query_or_mine(jql: Option<&str>) -> &str {
    let asked = jql.filter(|query| !query.trim().is_empty());
    asked.unwrap_or(MY_OPEN_ISSUES)
}

/// The issue a task's branch names, as its row shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct TaskIssue {
    pub key: String,
    pub summary: String,
    pub status_name: String,
    pub status_category: String,
    /// The account that knows it, for opening it or moving it later.
    pub account_id: String,
    /// Its page on the site.
    pub url: String,
}

/// What a bulk creation did: how many it made of how many, and why the rest
/// failed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct BulkReport {
    pub created: Vec<String>,
    pub total: u32,
    pub errors: Vec<String>,
}

/// A new issue as a form asks for it. An empty assignee leaves it unassigned.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
#[serde(rename_all = "camelCase")]
pub struct NewIssue {
    pub project: String,
    pub kind: String,
    pub summary: String,
    pub description: String,
    pub assignee_email: String,
}

/// The lane a card is dropped on: a board column by name, or a category on
/// a board without columns.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/"))]
pub struct LaneTarget {
    pub name: String,
    pub category: Option<BoardCategory>,
}

/// The user an account signs in as: who "mine" is on a board.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[cfg_attr(feature = "ts", ts(export, export_to = "../../../src/generated/bindings/", rename = "JiraMe"))]
#[serde(rename_all = "camelCase")]
pub struct Me {
    pub account_id: String,
    pub name: String,
}

/// `api/3/myself`: who the account is; None when Jira did not say.
pub fn parse_me(json: &Value) -> Option<Me> {
    let account_id = text(json, "/accountId");
    if account_id.is_empty() {
        return None;
    }
    Some(Me { account_id, name: text(json, "/displayName") })
}

/// A Jira issue key ("BEN-12"): what may go into a request path.
pub fn is_issue_key(key: &str) -> bool {
    let Some((project, number)) = key.split_once('-') else { return false };
    let starts_with_letter = project.chars().next().is_some_and(|c| c.is_ascii_uppercase());
    let project_is_valid = starts_with_letter && project.len() > 1 && project.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    project_is_valid && !number.is_empty() && number.chars().all(|c| c.is_ascii_digit())
}

fn checked_key(key: &str) -> Result<&str, String> {
    if is_issue_key(key) {
        return Ok(key);
    }
    Err(format!("No es una clave de issue: {key}"))
}

/// The body of a search: the list's fields, up to fifty issues.
pub fn search_body(jql: &str) -> Value {
    json!({ "jql": jql, "fields": LIST_FIELDS, "maxResults": 50 })
}

/// The fields of a new issue; the assignee by account id when there is one.
pub fn new_issue_body(issue: &NewIssue, assignee_id: Option<&str>) -> Value {
    let kind = if issue.kind.trim().is_empty() { "Task" } else { issue.kind.trim() };
    let mut fields = json!({
        "project": { "key": issue.project.trim() },
        "issuetype": { "name": kind },
        "summary": issue.summary.trim(),
        "description": issue.description,
    });
    if let Some(id) = assignee_id {
        fields["assignee"] = json!({ "accountId": id });
    }
    json!({ "fields": fields })
}

/// Whether `url` lives on the account's site: the only place its credentials
/// may be sent.
pub fn is_on_site(site: &str, url: &str) -> bool {
    let site = normalize_site(site);
    url.strip_prefix(site).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// An error answer as a message: the status and the start of the body.
fn http_error(status: u16, body: &str) -> String {
    let excerpt: String = body.chars().take(ERROR_BODY_CHARS).collect();
    format!("HTTP {status} — {excerpt}")
}

pub struct Client {
    account: Account,
    http: reqwest::Client,
}

/// The client of the saved account with `id`.
pub fn client_for(id: &str) -> Result<Client, String> {
    let account = crate::account::list()?.into_iter().find(|a| a.id == id).ok_or_else(|| format!("account '{id}' not found"))?;
    Ok(Client::new(account))
}

/// The issue a task's branch names, from the first account that knows it.
/// None when the branch names no issue or no account answers.
pub async fn find_task_issue(branch: &str) -> Option<TaskIssue> {
    let key = crate::issue::issue_key_of(branch)?;
    for account in crate::account::list().ok()? {
        if let Some(issue) = Client::new(account).task_issue(&key).await {
            return Some(issue);
        }
    }
    None
}

/// The HTTP client every Jira client uses: one connection pool, so a lookup
/// reuses the TLS connection the one before it opened.
fn shared_http() -> &'static reqwest::Client {
    static HTTP: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    HTTP.get_or_init(reqwest::Client::new)
}

impl Client {
    pub fn new(account: Account) -> Self {
        Client { account, http: shared_http().clone() }
    }

    pub fn account(&self) -> &Account {
        &self.account
    }

    /// The issue's page on the account's site.
    pub fn browse_url(&self, key: &str) -> String {
        browse_url(&self.account.site, key)
    }

    /// One authenticated REST call; the answer's JSON, or null when empty.
    async fn request(&self, method: reqwest::Method, path: &str, query: &[(&str, &str)], body: Option<Value>) -> Result<Value, String> {
        let mut request = self
            .http
            .request(method, api_url(&self.account.site, path))
            .query(query)
            .header("Authorization", basic_auth(&self.account.email, &self.account.token))
            .header("Accept", "application/json");
        if let Some(body) = body {
            request = request.header("Content-Type", "application/json").body(body.to_string());
        }
        let response = request.send().await.map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response.text().await.map_err(|e| e.to_string())?;
        if status >= 400 {
            return Err(http_error(status, &body));
        }
        if body.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str(&body).map_err(|e| e.to_string())
    }

    async fn get(&self, path: &str, query: &[(&str, &str)]) -> Result<Value, String> {
        self.request(reqwest::Method::GET, path, query, None).await
    }

    pub async fn search(&self, jql: &str) -> Result<Vec<Issue>, String> {
        Ok(parse_issues(&self.request(reqwest::Method::POST, "api/3/search/jql", &[], Some(search_body(jql))).await?))
    }

    /// The opened issue, with its linked pull requests when the instance
    /// reports them.
    pub async fn detail(&self, key: &str) -> Result<IssueDetail, String> {
        let key = checked_key(key)?;
        let json = self.get(&format!("api/2/issue/{key}"), &[("fields", DETAIL_FIELDS), ("expand", "renderedFields")]).await?;
        let mut detail = detail::parse_issue_detail(&json);
        // Only instances with the development panel answer this one.
        let dev = self.get(&format!("dev-info/0.10/issue/detail/{key}"), &[("_format", "summary")]).await.unwrap_or_default();
        detail.pull_requests = detail::parse_pull_requests(&dev);
        if detail.relations.is_epic {
            detail.relations.children = self.children(key).await.unwrap_or_default();
        }
        Ok(detail)
    }

    /// An epic's issues: those whose parent it is.
    pub async fn children(&self, key: &str) -> Result<Vec<crate::relations::LinkedIssue>, String> {
        let key = checked_key(key)?;
        let body = json!({ "jql": format!("parent = {key} ORDER BY status, key"), "fields": LIST_FIELDS, "maxResults": 100 });
        Ok(crate::relations::parse_children(&self.request(reqwest::Method::POST, "api/3/search/jql", &[], Some(body)).await?))
    }

    pub async fn comments(&self, key: &str) -> Result<Vec<Comment>, String> {
        let key = checked_key(key)?;
        Ok(detail::parse_comments(&self.get(&format!("api/2/issue/{key}/comment"), &[("maxResults", "30"), ("orderBy", "-created")]).await?))
    }

    pub async fn add_comment(&self, key: &str, body: &str) -> Result<(), String> {
        let key = checked_key(key)?;
        if body.trim().is_empty() {
            return Err("El comentario está vacío".into());
        }
        self.request(reqwest::Method::POST, &format!("api/2/issue/{key}/comment"), &[], Some(json!({ "body": body.trim() }))).await?;
        Ok(())
    }

    pub async fn set_description(&self, key: &str, description: &str) -> Result<(), String> {
        let key = checked_key(key)?;
        self.request(reqwest::Method::PUT, &format!("api/2/issue/{key}"), &[], Some(json!({ "fields": { "description": description } }))).await?;
        Ok(())
    }

    /// The original estimate, in Jira's notation ("2h", "1d 4h").
    pub async fn set_estimate(&self, key: &str, estimate: &str) -> Result<(), String> {
        let key = checked_key(key)?;
        let body = json!({ "update": { "timetracking": [{ "set": { "originalEstimate": estimate.trim() } }] } });
        self.request(reqwest::Method::PUT, &format!("api/2/issue/{key}"), &[], Some(body)).await?;
        Ok(())
    }

    /// Every transition Jira has for the issue.
    pub async fn transitions(&self, key: &str) -> Result<Vec<Transition>, String> {
        let key = checked_key(key)?;
        Ok(transition::parse_transitions(&self.get(&format!("api/2/issue/{key}/transitions"), &[]).await?))
    }

    pub async fn apply_transition(&self, key: &str, transition_id: &str) -> Result<(), String> {
        let key = checked_key(key)?;
        let body = json!({ "transition": { "id": transition_id } });
        self.request(reqwest::Method::POST, &format!("api/2/issue/{key}/transitions"), &[], Some(body)).await?;
        Ok(())
    }

    /// Moves the issue into a board lane, by the transition that leads there:
    /// into the board's column of that name, or into the lane's category on a
    /// board without columns.
    pub async fn move_to_lane(&self, key: &str, lane: &LaneTarget, columns: &[AgileColumn]) -> Result<(), String> {
        let transitions = self.transitions(key).await?;
        let found = match lane.category {
            Some(category) => transition::for_category(&transitions, category),
            None => transition::for_column(&transitions, &lane.name, columns),
        };
        let found = found.ok_or_else(|| format!("No hay transición disponible hacia \"{}\"", lane.name))?;
        self.apply_transition(key, &found.id).await
    }

    /// Who the account signs in as.
    pub async fn me(&self) -> Result<Me, String> {
        parse_me(&self.get("api/3/myself", &[]).await?).ok_or_else(|| "Jira no dijo quién eres".to_string())
    }

    /// The account id of the user with that email, if Jira knows one.
    pub async fn account_id_of(&self, email: &str) -> Result<Option<String>, String> {
        if email.trim().is_empty() {
            return Ok(None);
        }
        let users = self.get("api/2/user/search", &[("query", email.trim())]).await?;
        let id = users.get(0).map(|u| text(u, "/accountId")).filter(|id| !id.is_empty());
        Ok(id)
    }

    /// The assignee's account id; an error when the email names nobody.
    async fn assignee(&self, email: &str) -> Result<Option<String>, String> {
        if email.trim().is_empty() {
            return Ok(None);
        }
        let id = self.account_id_of(email).await?.ok_or_else(|| format!("Usuario no encontrado: {}", email.trim()))?;
        Ok(Some(id))
    }

    /// Creates the issue; its key.
    pub async fn create(&self, issue: &NewIssue) -> Result<String, String> {
        if issue.project.trim().is_empty() || issue.summary.trim().is_empty() {
            return Err("Faltan el proyecto o el resumen".into());
        }
        let assignee = self.assignee(&issue.assignee_email).await?;
        self.create_with(issue, assignee.as_deref()).await
    }

    async fn create_with(&self, issue: &NewIssue, assignee: Option<&str>) -> Result<String, String> {
        let answer = self.request(reqwest::Method::POST, "api/2/issue", &[], Some(new_issue_body(issue, assignee))).await?;
        Ok(text(&answer, "/key"))
    }

    /// Creates one issue per line of `lines` ("summary | description") in the
    /// project, all of the same type and assignee. One failing does not stop
    /// the rest.
    pub async fn create_bulk(&self, template: &NewIssue, lines: &str) -> Result<BulkReport, String> {
        let wanted = parse_bulk(lines);
        if template.project.trim().is_empty() || wanted.is_empty() {
            return Err("Faltan el proyecto o alguna línea".into());
        }
        let assignee = self.assignee(&template.assignee_email).await?;
        let mut report = BulkReport { total: wanted.len() as u32, ..BulkReport::default() };
        for line in wanted {
            let issue = NewIssue { summary: line.summary.clone(), description: line.description, ..template.clone() };
            match self.create_with(&issue, assignee.as_deref()).await {
                Ok(key) => report.created.push(key),
                Err(e) => report.errors.push(format!("{}: {}", line.summary, e.chars().take(80).collect::<String>())),
            }
        }
        Ok(report)
    }

    /// The agile boards whose name contains `filter` (all when empty).
    pub async fn boards(&self, filter: &str) -> Result<Vec<AgileBoard>, String> {
        let mut query = vec![("maxResults", "100")];
        if !filter.trim().is_empty() {
            query.push(("name", filter.trim()));
        }
        Ok(board::parse_boards(&self.get("agile/1.0/board", &query).await?))
    }

    pub async fn board_columns(&self, board_id: u64) -> Result<Vec<AgileColumn>, String> {
        Ok(board::parse_columns(&self.get(&format!("agile/1.0/board/{board_id}/configuration"), &[]).await?))
    }

    /// A board's issues: a scrum board's active sprint, or the whole board
    /// for a kanban one (which has no sprints).
    pub async fn board_issues(&self, board_id: u64) -> Result<Vec<Issue>, String> {
        let fields = LIST_FIELDS.join(",");
        let sprints = self.get(&format!("agile/1.0/board/{board_id}/sprint"), &[("state", "active"), ("maxResults", "1")]).await;
        let sprint = sprints.ok().and_then(|s| s.pointer("/values/0/id").and_then(Value::as_u64));
        let path = match sprint {
            Some(id) => format!("agile/1.0/sprint/{id}/issue"),
            None => format!("agile/1.0/board/{board_id}/issue"),
        };
        Ok(parse_issues(&self.get(&path, &[("fields", &fields), ("maxResults", "100")]).await?))
    }

    /// The issue a task's branch names, or none when Jira does not answer.
    pub async fn task_issue(&self, key: &str) -> Option<TaskIssue> {
        let key = checked_key(key).ok()?;
        let json = self.get(&format!("api/3/issue/{key}"), &[("fields", "summary,status")]).await.ok()?;
        let read_key = text(&json, "/key");
        let key = if read_key.is_empty() { key.to_string() } else { read_key };
        Some(TaskIssue {
            url: browse_url(&self.account.site, &key),
            key,
            summary: text(&json, "/fields/summary"),
            status_name: text(&json, "/fields/status/name"),
            status_category: text(&json, "/fields/status/statusCategory/key"),
            account_id: self.account.id.clone(),
        })
    }

    /// An image of the account (attachment, avatar) as a data URL. Only URLs
    /// on the account's own site get its credentials.
    pub async fn data_url(&self, url: &str) -> Result<String, String> {
        use base64::Engine;
        if !is_on_site(&self.account.site, url) {
            return Err(format!("not on {}: {url}", self.account.site));
        }
        let response = self
            .http
            .get(url)
            .header("Authorization", basic_auth(&self.account.email, &self.account.token))
            .send()
            .await
            .map_err(|e| e.to_string())?;
        let mime = response
            .headers()
            .get("content-type")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .unwrap_or("image/jpeg")
            .to_string();
        let bytes = response.bytes().await.map_err(|e| e.to_string())?;
        Ok(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(&bytes)))
    }
}

#[cfg(test)]
mod tests {
    /// A client per lookup opened a new TLS connection to Jira every time:
    /// every task's issue paid the handshake again.
    #[test]
    fn every_client_shares_one_connection_pool() {
        assert!(std::ptr::eq(super::shared_http(), super::shared_http()));
    }

    #[test]
    fn no_query_is_the_account_s_open_issues() {
        assert_eq!(super::query_or_mine(None), super::MY_OPEN_ISSUES);
        assert_eq!(super::query_or_mine(Some("  ")), super::MY_OPEN_ISSUES);
        assert_eq!(super::query_or_mine(Some("project = KAN")), "project = KAN");
    }

    use super::*;

    #[test]
    fn the_account_knows_who_it_is() {
        let me = parse_me(&json!({ "accountId": "u-1", "displayName": "Roman Gómez", "emailAddress": "r@x" }));
        assert_eq!(me, Some(Me { account_id: "u-1".into(), name: "Roman Gómez".into() }));
        assert_eq!(parse_me(&json!({ "displayName": "no id" })), None);
    }

    #[test]
    fn only_issue_keys_go_into_a_path() {
        assert!(is_issue_key("BEN-12"));
        assert!(is_issue_key("A2B-7"));
        for bad in ["ben-12", "BEN-", "-12", "BEN-12/../x", "B-1", "BEN12", "BEN-1a", ""] {
            assert!(!is_issue_key(bad), "{bad}");
        }
    }

    #[test]
    fn a_search_asks_for_the_list_fields() {
        assert_eq!(search_body("project = X"), json!({ "jql": "project = X", "fields": ["summary", "status", "issuetype", "assignee"], "maxResults": 50 }));
    }

    #[test]
    fn a_new_issue_defaults_to_a_task_and_names_its_assignee() {
        let issue = NewIssue { project: " BEN ".into(), summary: " Fix ".into(), description: "d".into(), ..NewIssue::default() };
        assert_eq!(new_issue_body(&issue, None), json!({ "fields": {
            "project": { "key": "BEN" }, "issuetype": { "name": "Task" }, "summary": "Fix", "description": "d"
        }}));
        let assigned = new_issue_body(&NewIssue { kind: "Bug".into(), ..issue }, Some("u-1"));
        assert_eq!(assigned["fields"]["assignee"], json!({ "accountId": "u-1" }));
        assert_eq!(assigned["fields"]["issuetype"], json!({ "name": "Bug" }));
    }

    #[test]
    fn credentials_only_go_to_the_accounts_site() {
        assert!(is_on_site("https://a.atlassian.net/", "https://a.atlassian.net/secure/attachment/1/x.png"));
        assert!(!is_on_site("https://a.atlassian.net", "https://a.atlassian.net.evil.com/x"));
        assert!(!is_on_site("https://a.atlassian.net", "https://evil.com/?https://a.atlassian.net"));
    }

    #[test]
    fn an_error_answer_keeps_its_status_and_the_start_of_the_body() {
        let long = "x".repeat(500);
        let message = http_error(404, &long);
        assert!(message.starts_with("HTTP 404 — "));
        assert_eq!(message.chars().filter(|c| *c == 'x').count(), 300);
    }
}
