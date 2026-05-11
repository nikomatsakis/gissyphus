use serde::Deserialize;

const GITHUB_API: &str = "https://api.github.com";

/// A parsed GitHub notification thread (from the API response).
#[derive(Debug, Clone)]
pub struct NotificationThread {
    pub github_id: String,
    pub repo: String,
    pub subject_type: String,
    pub subject_number: Option<i32>,
    pub subject_title: String,
    pub subject_url: String,
    pub reason: String,
    pub unread: bool,
    pub updated_at: String,
    pub archived: bool,
}

/// A parsed comment from the GitHub API.
#[derive(Debug, Clone)]
pub struct Comment {
    pub github_id: String,
    pub kind: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
}

// --- Raw API response types ---

#[derive(Deserialize)]
struct ApiNotification {
    id: String,
    repository: ApiRepository,
    subject: ApiSubject,
    reason: String,
    unread: bool,
    updated_at: String,
}

#[derive(Deserialize)]
struct ApiRepository {
    full_name: String,
    #[serde(default)]
    archived: bool,
}

#[derive(Deserialize)]
struct ApiSubject {
    title: String,
    url: Option<String>,
    #[serde(rename = "type")]
    subject_type: String,
}

#[derive(Deserialize)]
struct ApiComment {
    id: u64,
    user: Option<ApiUser>,
    body: Option<String>,
    created_at: String,
}

#[derive(Deserialize)]
struct ApiUser {
    login: String,
}

fn extract_number(url: &str) -> Option<i32> {
    url.rsplit('/').next()?.parse().ok()
}

fn parse_notifications(json: &str) -> anyhow::Result<Vec<NotificationThread>> {
    let notifications: Vec<ApiNotification> = serde_json::from_str(json)?;
    Ok(notifications
        .into_iter()
        .map(|n| {
            let subject_url = n.subject.url.unwrap_or_default();
            NotificationThread {
                github_id: n.id,
                repo: n.repository.full_name,
                subject_type: n.subject.subject_type,
                subject_number: extract_number(&subject_url),
                subject_title: n.subject.title,
                subject_url,
                reason: n.reason,
                unread: n.unread,
                updated_at: n.updated_at,
                archived: n.repository.archived,
            }
        })
        .collect())
}

fn parse_comments(json: &str, kind: &str) -> anyhow::Result<Vec<Comment>> {
    let comments: Vec<ApiComment> = serde_json::from_str(json)?;
    Ok(comments
        .into_iter()
        .map(|c| Comment {
            github_id: c.id.to_string(),
            kind: kind.to_string(),
            author: c.user.map(|u| u.login),
            body: c.body.unwrap_or_default(),
            created_at: c.created_at,
        })
        .collect())
}

/// Call `gh api <endpoint>` and return stdout.
fn gh_api(endpoint: &str) -> anyhow::Result<String> {
    let output = std::process::Command::new("gh")
        .args(["api", endpoint])
        .output()?;
    if !output.status.success() {
        anyhow::bail!(
            "gh api {endpoint} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8(output.stdout)?)
}

/// Fetch JSON from a custom base URL via reqwest (for tests with FakeGitHub).
async fn reqwest_get(url: &str) -> anyhow::Result<String> {
    let resp = reqwest::Client::new()
        .get(url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    resp.error_for_status_ref()?;
    Ok(resp.text().await?)
}

/// Poll GitHub notifications. Uses `gh api` for real GitHub, reqwest for custom base_url.
pub async fn poll_notifications(base_url: &str) -> anyhow::Result<Vec<NotificationThread>> {
    let json = if base_url == GITHUB_API {
        gh_api("/notifications")?
    } else {
        reqwest_get(&format!("{base_url}/notifications")).await?
    };
    parse_notifications(&json)
}

/// Fetch issue/PR comments. Uses `gh api` for real GitHub, reqwest for custom base_url.
pub async fn fetch_issue_comments(
    base_url: &str,
    owner: &str,
    repo: &str,
    number: i32,
) -> anyhow::Result<Vec<Comment>> {
    let endpoint = format!("/repos/{owner}/{repo}/issues/{number}/comments");
    let json = if base_url == GITHUB_API {
        gh_api(&endpoint)?
    } else {
        reqwest_get(&format!("{base_url}{endpoint}")).await?
    };
    parse_comments(&json, "comment")
}

/// Fetch PR review comments (inline code comments). Uses `gh api` for real GitHub, reqwest for custom base_url.
pub async fn fetch_review_comments(
    base_url: &str,
    owner: &str,
    repo: &str,
    number: i32,
) -> anyhow::Result<Vec<Comment>> {
    let endpoint = format!("/repos/{owner}/{repo}/pulls/{number}/comments");
    let json = if base_url == GITHUB_API {
        gh_api(&endpoint)?
    } else {
        reqwest_get(&format!("{base_url}{endpoint}")).await?
    };
    parse_comments(&json, "review_comment")
}

/// Fetch PR reviews (approve/request changes with body). Uses `gh api` for real GitHub, reqwest for custom base_url.
pub async fn fetch_reviews(
    base_url: &str,
    owner: &str,
    repo: &str,
    number: i32,
) -> anyhow::Result<Vec<Comment>> {
    let endpoint = format!("/repos/{owner}/{repo}/pulls/{number}/reviews");
    let json = if base_url == GITHUB_API {
        gh_api(&endpoint)?
    } else {
        reqwest_get(&format!("{base_url}{endpoint}")).await?
    };
    parse_comments(&json, "review")
}

/// Metadata for a PR or issue.
#[derive(Debug, Clone)]
pub struct SubjectMetadata {
    pub status: String,
    pub author: Option<String>,
    pub labels: Vec<String>,
    pub draft: bool,
    pub assignees: Vec<String>,
}

#[derive(Deserialize)]
struct ApiPullRequest {
    state: String,
    merged: Option<bool>,
    draft: Option<bool>,
    user: Option<ApiUser>,
    labels: Option<Vec<ApiLabel>>,
    assignees: Option<Vec<ApiUser>>,
}

#[derive(Deserialize)]
struct ApiIssue {
    state: String,
    user: Option<ApiUser>,
    labels: Option<Vec<ApiLabel>>,
    assignees: Option<Vec<ApiUser>>,
}

#[derive(Deserialize)]
struct ApiLabel {
    name: String,
}

fn parse_pr_metadata(json: &str) -> anyhow::Result<SubjectMetadata> {
    let pr: ApiPullRequest = serde_json::from_str(json)?;
    let status = if pr.merged.unwrap_or(false) {
        "merged"
    } else {
        &pr.state
    };
    Ok(SubjectMetadata {
        status: status.to_string(),
        author: pr.user.map(|u| u.login),
        labels: pr
            .labels
            .unwrap_or_default()
            .into_iter()
            .map(|l| l.name)
            .collect(),
        draft: pr.draft.unwrap_or(false),
        assignees: pr
            .assignees
            .unwrap_or_default()
            .into_iter()
            .map(|u| u.login)
            .collect(),
    })
}

fn parse_issue_metadata(json: &str) -> anyhow::Result<SubjectMetadata> {
    let issue: ApiIssue = serde_json::from_str(json)?;
    Ok(SubjectMetadata {
        status: issue.state.clone(),
        author: issue.user.map(|u| u.login),
        labels: issue
            .labels
            .unwrap_or_default()
            .into_iter()
            .map(|l| l.name)
            .collect(),
        draft: false,
        assignees: issue
            .assignees
            .unwrap_or_default()
            .into_iter()
            .map(|u| u.login)
            .collect(),
    })
}

/// Fetch PR metadata from GitHub.
pub async fn fetch_pull_request(
    base_url: &str,
    owner: &str,
    repo: &str,
    number: i32,
) -> anyhow::Result<SubjectMetadata> {
    let endpoint = format!("/repos/{owner}/{repo}/pulls/{number}");
    let json = if base_url == GITHUB_API {
        gh_api(&endpoint)?
    } else {
        reqwest_get(&format!("{base_url}{endpoint}")).await?
    };
    parse_pr_metadata(&json)
}

/// Fetch issue metadata from GitHub.
pub async fn fetch_issue(
    base_url: &str,
    owner: &str,
    repo: &str,
    number: i32,
) -> anyhow::Result<SubjectMetadata> {
    let endpoint = format!("/repos/{owner}/{repo}/issues/{number}");
    let json = if base_url == GITHUB_API {
        gh_api(&endpoint)?
    } else {
        reqwest_get(&format!("{base_url}{endpoint}")).await?
    };
    parse_issue_metadata(&json)
}

/// Content fetched from a GitHub URL.
#[derive(Debug)]
pub struct FetchedContent {
    pub author: Option<String>,
    pub body: String,
    pub content_type: String,
}

#[derive(Deserialize)]
struct ApiCommentBody {
    user: Option<ApiUser>,
    body: Option<String>,
}

#[derive(Deserialize)]
#[allow(dead_code)]
struct ApiIssueBody {
    user: Option<ApiUser>,
    body: Option<String>,
    title: String,
}

/// Parse a GitHub URL and fetch its content.
/// Supports:
/// - Issue/PR comment: https://github.com/owner/repo/issues/N#issuecomment-ID
/// - Issue/PR body: https://github.com/owner/repo/issues/N or /pull/N
pub async fn fetch_content_by_url(base_url: &str, url: &str) -> anyhow::Result<FetchedContent> {
    // Strip the github.com prefix to get path segments
    let path = url
        .strip_prefix("https://github.com/")
        .ok_or_else(|| anyhow::anyhow!("not a GitHub URL: {url}"))?;

    // Check for comment fragment
    if let Some((path_part, fragment)) = path.split_once('#') {
        let segments: Vec<&str> = path_part.split('/').collect();
        if segments.len() < 4 {
            anyhow::bail!("unsupported URL: {url}");
        }
        let (owner, repo) = (segments[0], segments[1]);

        if let Some(comment_id) = fragment.strip_prefix("issuecomment-") {
            let endpoint = format!("/repos/{owner}/{repo}/issues/comments/{comment_id}");
            let json = fetch_api(base_url, &endpoint).await?;
            let comment: ApiCommentBody = serde_json::from_str(&json)?;
            return Ok(FetchedContent {
                author: comment.user.map(|u| u.login),
                body: comment.body.unwrap_or_default(),
                content_type: "comment".to_string(),
            });
        }
        if let Some(comment_id) = fragment.strip_prefix("discussion_r") {
            let endpoint = format!("/repos/{owner}/{repo}/pulls/comments/{comment_id}");
            let json = fetch_api(base_url, &endpoint).await?;
            let comment: ApiCommentBody = serde_json::from_str(&json)?;
            return Ok(FetchedContent {
                author: comment.user.map(|u| u.login),
                body: comment.body.unwrap_or_default(),
                content_type: "review comment".to_string(),
            });
        }
        if let Some(review_id) = fragment.strip_prefix("pullrequestreview-") {
            let number = segments[3];
            let endpoint = format!("/repos/{owner}/{repo}/pulls/{number}/reviews/{review_id}");
            let json = fetch_api(base_url, &endpoint).await?;
            let comment: ApiCommentBody = serde_json::from_str(&json)?;
            return Ok(FetchedContent {
                author: comment.user.map(|u| u.login),
                body: comment.body.unwrap_or_default(),
                content_type: "review".to_string(),
            });
        }
        anyhow::bail!("unsupported URL fragment: {url}");
    }

    // Issue/PR body: owner/repo/issues/N or owner/repo/pull/N
    let segments: Vec<&str> = path.split('/').collect();
    if segments.len() >= 4 {
        let (owner, repo, kind, number) = (segments[0], segments[1], segments[2], segments[3]);
        match kind {
            "issues" | "pull" => {
                let api_kind = if kind == "pull" { "pulls" } else { "issues" };
                let endpoint = format!("/repos/{owner}/{repo}/{api_kind}/{number}");
                let json = fetch_api(base_url, &endpoint).await?;
                let issue: ApiIssueBody = serde_json::from_str(&json)?;
                return Ok(FetchedContent {
                    author: issue.user.map(|u| u.login),
                    body: issue.body.unwrap_or_default(),
                    content_type: format!("{kind} body"),
                });
            }
            _ => {}
        }
    }

    anyhow::bail!("unsupported GitHub URL: {url}")
}

/// A search result item from the GitHub search API.
#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct SearchItem {
    pub repo: String,
    pub number: i32,
    pub title: String,
    pub kind: String,
    pub status: String,
    pub author: Option<String>,
    pub labels: Vec<String>,
    pub updated_at: String,
}

#[derive(Deserialize)]
struct ApiSearchResponse {
    items: Vec<ApiSearchItem>,
}

#[derive(Deserialize)]
struct ApiSearchItem {
    number: i32,
    title: String,
    state: String,
    user: Option<ApiUser>,
    labels: Option<Vec<ApiLabel>>,
    updated_at: String,
    repository_url: String,
    pull_request: Option<serde_json::Value>,
}

/// Search GitHub issues/PRs with a query string. Returns all results (across all orgs).
pub async fn search_issues(base_url: &str, query: &str) -> anyhow::Result<Vec<SearchItem>> {
    let encoded = urlencoding::encode(query);
    let endpoint = format!("/search/issues?q={encoded}&sort=updated&per_page=100");
    let json = fetch_api(base_url, &endpoint).await?;
    let resp: ApiSearchResponse = serde_json::from_str(&json)?;
    Ok(resp
        .items
        .into_iter()
        .map(|item| {
            // repository_url is like "https://api.github.com/repos/owner/repo"
            let repo = item
                .repository_url
                .rsplit("/repos/")
                .next()
                .unwrap_or("")
                .to_string();
            let kind = if item.pull_request.is_some() {
                "PullRequest"
            } else {
                "Issue"
            };
            SearchItem {
                repo,
                number: item.number,
                title: item.title,
                kind: kind.to_string(),
                status: item.state,
                author: item.user.map(|u| u.login),
                labels: item
                    .labels
                    .unwrap_or_default()
                    .into_iter()
                    .map(|l| l.name)
                    .collect(),
                updated_at: item.updated_at,
            }
        })
        .collect())
}

async fn fetch_api(base_url: &str, endpoint: &str) -> anyhow::Result<String> {
    if base_url == GITHUB_API {
        gh_api(endpoint)
    } else {
        reqwest_get(&format!("{base_url}{endpoint}")).await
    }
}
