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
/// If the schema version is old, backs up the old file and migrates data.
pub async fn open(path: &Path) -> anyhow::Result<Db> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let action = if path.exists() {
        check_version(path)?
    } else {
        OpenAction::Fresh
    };

    match action {
        OpenAction::Current => {}
        OpenAction::Fresh => {
            create_fresh(path).await?;
        }
        OpenAction::Migrate { from_version } => {
            migrate(path, from_version).await?;
        }
    }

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

    Ok(db)
}

/// Create a fresh database with the current schema.
async fn create_fresh(path: &Path) -> anyhow::Result<()> {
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
    db.push_schema()
        .await
        .map_err(|e| anyhow::anyhow!("failed to create schema: {e}"))?;
    set_version(path)?;
    seed_default_searches(&db).await?;
    Ok(())
}

/// Migrate from an old schema version.
/// Backs up the old file, creates a fresh DB, copies data.
async fn migrate(path: &Path, from_version: i32) -> anyhow::Result<()> {
    // Back up old file
    let backup = path.with_extension(format!("v{from_version}.db"));
    std::fs::rename(path, &backup)?;
    tracing::info!(
        from = from_version,
        to = SCHEMA_VERSION,
        backup = %backup.display(),
        "migrating database"
    );

    // Create fresh DB with current schema
    create_fresh(path).await?;

    // Copy data from backup
    let old = rusqlite::Connection::open(&backup)?;
    let new = rusqlite::Connection::open(path)?;

    migrate_data(&old, &new, from_version)?;

    Ok(())
}

/// Copy data from old DB to new DB.
/// Each table is migrated individually — if a table didn't exist in the
/// old version, it's skipped. Column mismatches are handled per-table.
fn migrate_data(
    old: &rusqlite::Connection,
    new: &rusqlite::Connection,
    _from_version: i32,
) -> anyhow::Result<()> {
    // Helper: check if a table exists in the old DB
    let has_table = |name: &str| -> bool {
        old.query_row(
            "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name=?1",
            [name],
            |row| row.get::<_, bool>(0),
        )
        .unwrap_or(false)
    };

    // Notes — most important to preserve
    if has_table("notes") {
        let mut stmt =
            old.prepare("SELECT scope, summary, details, created_at, updated_at FROM notes")?;
        let mut insert = new.prepare(
            "INSERT INTO notes (scope, summary, details, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        for row in rows {
            let (scope, summary, details, created_at, updated_at) = row?;
            insert.execute(rusqlite::params![
                scope, summary, details, created_at, updated_at
            ])?;
        }
    }

    // ThreadState — triage state worth preserving
    if has_table("thread_states") {
        let mut stmt =
            old.prepare("SELECT thread_id, summary, read_up_to, has_follow_up FROM thread_states")?;
        let mut insert = new.prepare(
            "INSERT INTO thread_states (thread_id, summary, read_up_to, has_follow_up) VALUES (?1, ?2, ?3, ?4)"
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, i32>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<i32>>(2)?,
                row.get::<_, bool>(3)?,
            ))
        })?;
        for row in rows {
            let (thread_id, summary, read_up_to, has_follow_up) = row?;
            insert.execute(rusqlite::params![
                thread_id,
                summary,
                read_up_to,
                has_follow_up
            ])?;
        }
    }

    // SavedSearch — user-configured searches
    if has_table("saved_searchs") {
        let mut stmt = old.prepare("SELECT name, query FROM saved_searchs")?;
        let mut insert =
            new.prepare("INSERT OR IGNORE INTO saved_searchs (name, query) VALUES (?1, ?2)")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        for row in rows {
            let (name, query) = row?;
            insert.execute(rusqlite::params![name, query])?;
        }
    }

    // MyQueue — curated attention list
    if has_table("my_queues") {
        // Handle both old (repo/number/title) and new (scope/reason) schemas
        let has_scope: bool = old.prepare("SELECT scope FROM my_queues LIMIT 0").is_ok();

        if has_scope {
            let mut stmt =
                old.prepare("SELECT scope, reason, auto_managed, dismissed FROM my_queues")?;
            let mut insert = new.prepare(
                "INSERT INTO my_queues (scope, reason, auto_managed, dismissed) VALUES (?1, ?2, ?3, ?4)"
            )?;
            let rows = stmt.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, bool>(2)?,
                    row.get::<_, bool>(3)?,
                ))
            })?;
            for row in rows {
                let (scope, reason, auto_managed, dismissed) = row?;
                insert.execute(rusqlite::params![scope, reason, auto_managed, dismissed])?;
            }
        }
        // Old format (repo/number) — skip, will be repopulated by sync
    }

    // GithubThreads, Events, GithubSubjects, ActivityLog — re-fetchable,
    // but migrate them to avoid a full re-sync
    if has_table("github_threads") {
        new.execute_batch(&format!(
            "ATTACH DATABASE '{}' AS old",
            old.path().unwrap_or("")
        ))?;
        // Copy tables that exist and have matching schemas
        for table in [
            "github_threads",
            "events",
            "activity_logs",
            "github_subjects",
        ] {
            if has_table(table) {
                // Get column names from new DB
                let cols: Vec<String> = new
                    .prepare(&format!("PRAGMA table_info({table})"))?
                    .query_map([], |row| row.get::<_, String>(1))?
                    .filter_map(|r| r.ok())
                    .collect();
                // Get column names from old DB
                let old_cols: Vec<String> = old
                    .prepare(&format!("PRAGMA table_info({table})"))?
                    .query_map([], |row| row.get::<_, String>(1))?
                    .filter_map(|r| r.ok())
                    .collect();
                // Only copy columns that exist in both
                let common: Vec<&String> = cols.iter().filter(|c| old_cols.contains(c)).collect();
                if !common.is_empty() {
                    let col_list = common
                        .iter()
                        .map(|c| c.as_str())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let sql = format!(
                        "INSERT INTO {table} ({col_list}) SELECT {col_list} FROM old.{table}"
                    );
                    new.execute_batch(&sql).ok(); // Best-effort
                }
            }
        }
        new.execute_batch("DETACH DATABASE old")?;
    }

    Ok(())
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

enum OpenAction {
    Current,
    Fresh,
    Migrate { from_version: i32 },
}

/// Check the schema_version table. Returns what to do.
fn check_version(path: &Path) -> anyhow::Result<OpenAction> {
    let conn = rusqlite::Connection::open(path)?;

    let table_exists: bool = conn.query_row(
        "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='schema_version'",
        [],
        |row| row.get(0),
    )?;

    if !table_exists {
        return Ok(OpenAction::Migrate { from_version: 0 });
    }

    let version: i32 = conn
        .query_row("SELECT version FROM schema_version LIMIT 1", [], |row| {
            row.get(0)
        })
        .unwrap_or(0);

    if version == SCHEMA_VERSION {
        Ok(OpenAction::Current)
    } else {
        Ok(OpenAction::Migrate {
            from_version: version,
        })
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
