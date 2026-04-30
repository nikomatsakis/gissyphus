/// Schema v7 — current version.

#[derive(Debug, toasty::Model)]
pub struct GithubThread {
    #[key]
    #[auto]
    pub id: i32,
    #[unique]
    pub github_id: String,
    pub repo: String,
    pub subject_type: String,
    pub subject_number: Option<i32>,
    pub subject_title: String,
    pub subject_url: String,
    pub reason: String,
    pub unread: bool,
    pub updated_at: String,
    pub our_last_seen: Option<String>,
    pub created_at: String,
}

#[derive(Debug, toasty::Model)]
pub struct Event {
    #[key]
    #[auto]
    pub id: i32,
    pub thread_id: i32,
    pub kind: String,
    pub author: Option<String>,
    pub body: Option<String>,
    pub github_id: Option<String>,
    pub created_at: String,
    pub fetched_at: String,
}

#[derive(Debug, toasty::Model)]
pub struct Note {
    #[key]
    #[auto]
    pub id: i32,
    #[unique]
    pub scope: String,
    pub summary: String,
    pub details: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, toasty::Model)]
pub struct ActivityLog {
    #[key]
    #[auto]
    pub id: i32,
    pub timestamp: String,
    pub action: String,
    pub scope: Option<String>,
    pub detail: Option<String>,
}

#[derive(Debug, toasty::Model)]
pub struct GithubSubject {
    #[key]
    #[auto]
    pub id: i32,
    pub repo: String,
    pub number: i32,
    pub status: String,
    pub author: Option<String>,
    pub labels: String,
    pub draft: bool,
    pub assignees: String,
    pub fetched_at: String,
}

#[derive(Debug, toasty::Model)]
pub struct ThreadState {
    #[key]
    #[auto]
    pub id: i32,
    pub thread_id: i32,
    pub summary: String,
    pub read_up_to: Option<i32>,
    pub has_follow_up: bool,
    pub snoozed_until: Option<String>,
}

#[derive(Debug, toasty::Model)]
pub struct MyQueue {
    #[key]
    #[auto]
    pub id: i32,
    pub scope: String,
    pub reason: String,
    pub auto_managed: bool,
    pub dismissed: bool,
}

#[derive(Debug, toasty::Model)]
pub struct SavedSearch {
    #[key]
    #[auto]
    pub id: i32,
    #[unique]
    pub name: String,
    pub query: String,
}
