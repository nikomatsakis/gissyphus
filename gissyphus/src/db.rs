use std::path::Path;

use toasty::Db;
use toasty_driver_sqlite::Sqlite;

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

    /// "owner/repo"
    pub repo: String,

    /// Issue/PR number
    pub number: i32,

    /// "open", "closed", "merged"
    pub status: String,

    /// PR/issue author login
    pub author: Option<String>,

    /// JSON array of label names
    pub labels: String,

    /// Whether this is a draft PR
    pub draft: bool,

    /// JSON array of assignee logins
    pub assignees: String,

    /// When we last fetched this subject
    pub fetched_at: String,
}

#[derive(Debug, toasty::Model)]
pub struct ThreadState {
    #[key]
    #[auto]
    pub id: i32,

    /// FK to GithubThread.id
    pub thread_id: i32,

    /// Agent's one-liner triage summary
    pub summary: String,

    /// Event ID waterline — events with id > read_up_to are "unread"
    pub read_up_to: Option<i32>,

    /// Whether the user needs to take action
    pub has_follow_up: bool,
}

/// The user's curated attention list. Items are added automatically
/// (from notifications and saved searches) or manually by the agent.
#[derive(Debug, toasty::Model)]
pub struct MyQueue {
    #[key]
    #[auto]
    pub id: i32,

    /// Thread scope (e.g. "github:rust-lang/rust#123")
    pub scope: String,

    /// Why it's in the queue: search name, "notification", or agent-chosen reason
    pub reason: String,

    /// true = managed by sync (removed when search/notification no longer returns it)
    /// false = agent-managed (persists until explicitly removed)
    pub auto_managed: bool,

    /// true = user/agent dismissed this; hidden from ls but not deleted
    /// (prevents auto re-add from same reason)
    pub dismissed: bool,
}

/// A saved search query that feeds into the queue during sync.
#[derive(Debug, toasty::Model)]
pub struct SavedSearch {
    #[key]
    #[auto]
    pub id: i32,

    /// Short name for this search (e.g. "assigned_prs", "fcp_pending")
    #[unique]
    pub name: String,

    /// GitHub search query (e.g. "assignee:@me is:open is:pr")
    pub query: String,
}

/// Current schema version. Bump this whenever models change.
const SCHEMA_VERSION: i32 = 7;

/// Open (or create) the database at the given path.
/// If the schema version doesn't match, nuke all tables and recreate.
pub async fn open(path: &Path) -> anyhow::Result<Db> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let needs_create = if path.exists() {
        let action = check_version(path)?;
        match action {
            VersionAction::Current => false,
            VersionAction::NukeAndRecreate => {
                std::fs::remove_file(path)?;
                true
            }
        }
    } else {
        true
    };

    let driver = Sqlite::open(path);
    let db = Db::builder()
        .models(toasty::models!(
            GithubThread,
            Event,
            Note,
            ActivityLog,
            GithubSubject,
            ThreadState,
            MyQueue,
            SavedSearch
        ))
        .build(driver)
        .await
        .map_err(|e| anyhow::anyhow!("failed to open database: {e}"))?;

    if needs_create {
        db.push_schema()
            .await
            .map_err(|e| anyhow::anyhow!("failed to create schema: {e}"))?;
        set_version(path)?;
        seed_default_searches(&db).await?;
    }

    Ok(db)
}

async fn seed_default_searches(db: &Db) -> anyhow::Result<()> {
    let defaults = [
        ("assigned", "assignee:@me is:open"),
        ("review_requested", "review-requested:@me is:open"),
    ];
    for (name, query) in defaults {
        SavedSearch::create()
            .name(name)
            .query(query)
            .exec(&mut db.clone())
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}

enum VersionAction {
    Current,
    NukeAndRecreate,
}

/// Check the schema_version table. Returns what to do.
fn check_version(path: &Path) -> anyhow::Result<VersionAction> {
    let conn = rusqlite::Connection::open(path)?;

    // Check if schema_version table exists
    let table_exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='schema_version'",
        [],
        |row| row.get(0),
    )?;

    if !table_exists {
        return Ok(VersionAction::NukeAndRecreate);
    }

    let version: i32 = conn
        .query_row("SELECT version FROM schema_version LIMIT 1", [], |row| {
            row.get(0)
        })
        .unwrap_or(0);

    if version == SCHEMA_VERSION {
        Ok(VersionAction::Current)
    } else {
        Ok(VersionAction::NukeAndRecreate)
    }
}

/// Write the current schema version into the DB.
fn set_version(path: &Path) -> anyhow::Result<()> {
    let conn = rusqlite::Connection::open(path)?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_version (version INTEGER NOT NULL);
         DELETE FROM schema_version;",
    )?;
    conn.execute(
        "INSERT INTO schema_version (version) VALUES (?1)",
        [SCHEMA_VERSION],
    )?;
    Ok(())
}
