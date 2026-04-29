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
}

/// A parsed comment from the GitHub API.
#[derive(Debug, Clone)]
pub struct Comment {
    pub github_id: String,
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
            }
        })
        .collect())
}

fn parse_comments(json: &str) -> anyhow::Result<Vec<Comment>> {
    let comments: Vec<ApiComment> = serde_json::from_str(json)?;
    Ok(comments
        .into_iter()
        .map(|c| Comment {
            github_id: c.id.to_string(),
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
    parse_comments(&json)
}
