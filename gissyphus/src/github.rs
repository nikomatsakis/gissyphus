use serde::Deserialize;

/// Get a GitHub token via `gh auth token`.
pub fn get_token() -> anyhow::Result<String> {
    let output = std::process::Command::new("gh")
        .args(["auth", "token"])
        .output()?;
    if !output.status.success() {
        anyhow::bail!(
            "gh auth token failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_string())
}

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

/// Raw API response types (only the fields we need).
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

/// Extract the issue/PR number from a GitHub API URL like
/// `https://api.github.com/repos/owner/repo/issues/123`
fn extract_number(url: &str) -> Option<i32> {
    url.rsplit('/').next()?.parse().ok()
}

/// Poll GitHub notifications API. Returns parsed threads.
pub async fn poll_notifications(
    base_url: &str,
    token: &str,
) -> anyhow::Result<Vec<NotificationThread>> {
    let url = format!("{base_url}/notifications");
    let resp = reqwest::Client::new()
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;

    if resp.status() == 304 {
        return Ok(vec![]);
    }
    resp.error_for_status_ref()?;

    let notifications: Vec<ApiNotification> = resp.json().await?;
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

/// A parsed comment from the GitHub API.
#[derive(Debug, Clone)]
pub struct Comment {
    pub github_id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: String,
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

/// Fetch issue/PR comments from GitHub.
pub async fn fetch_issue_comments(
    base_url: &str,
    token: &str,
    owner: &str,
    repo: &str,
    number: i32,
) -> anyhow::Result<Vec<Comment>> {
    let url = format!("{base_url}/repos/{owner}/{repo}/issues/{number}/comments");
    let resp = reqwest::Client::new()
        .get(&url)
        .header("Authorization", format!("Bearer {token}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await?;
    resp.error_for_status_ref()?;

    let comments: Vec<ApiComment> = resp.json().await?;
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
