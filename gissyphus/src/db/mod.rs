pub mod v7;

// Current schema — all other code uses these types via `db::Note`, etc.
pub use v7::*;

use std::path::Path;

use toasty::Db;
use toasty_driver_sqlite::Sqlite;

/// Current schema version.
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

    let db = build_db(path).await?;

    Ok(db)
}

/// Build a Db from models for a given path (used by both open and migration).
async fn build_db(path: &Path) -> anyhow::Result<Db> {
    let driver = Sqlite::open(path);
    Db::builder()
        .models(toasty::models!(
            v7::GithubThread,
            v7::Event,
            v7::Note,
            v7::ActivityLog,
            v7::GithubSubject,
            v7::ThreadState,
            v7::MyQueue,
            v7::SavedSearch
        ))
        .build(driver)
        .await
        .map_err(|e| anyhow::anyhow!("failed to open database: {e}"))
}

/// Create a fresh database with the current schema.
async fn create_fresh(path: &Path) -> anyhow::Result<()> {
    let db = build_db(path).await?;
    db.push_schema()
        .await
        .map_err(|e| anyhow::anyhow!("failed to create schema: {e}"))?;
    set_version(path)?;
    seed_default_searches(&db).await?;
    Ok(())
}

/// Migrate from an old schema version.
/// Backs up the old file, creates a fresh DB, copies data using Toasty.
async fn migrate(path: &Path, from_version: i32) -> anyhow::Result<()> {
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

    // For very old DBs (no version table or pre-v7), just back up and start fresh.
    // We can only do type-safe migration between known schema versions.
    if from_version < SCHEMA_VERSION {
        // Check if the old DB has the tables we expect for migration
        let old_conn = rusqlite::Connection::open(&backup)?;
        let has_notes: bool = old_conn
            .query_row(
                "SELECT COUNT(*) > 0 FROM sqlite_master WHERE type='table' AND name='notes'",
                [],
                |row| row.get(0),
            )
            .unwrap_or(false);

        if has_notes {
            let mut old_db = build_db(&backup).await?;
            let mut new_db = build_db(path).await?;
            if let Err(e) = migrate_v7(&mut old_db, &mut new_db).await {
                tracing::warn!(?e, "migration failed, starting fresh (backup preserved)");
            }
        } else {
            tracing::info!("old DB has no recognizable tables, starting fresh");
        }
    }

    Ok(())
}

/// Migrate data using Toasty models (type-safe).
/// This handles any version that has the same v7 schema shape.
/// When v8 is introduced, add a migrate_v7_to_v8 function that
/// reads v7 types and writes v8 types.
async fn migrate_v7(old: &mut Db, new: &mut Db) -> anyhow::Result<()> {
    // Notes
    let notes = Note::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for n in &notes {
        Note::create()
            .scope(&n.scope)
            .summary(&n.summary)
            .details(&n.details)
            .created_at(&n.created_at)
            .updated_at(&n.updated_at)
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // SavedSearches
    let searches = SavedSearch::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for s in &searches {
        // Skip defaults that were already seeded
        let existing = SavedSearch::filter(SavedSearch::fields().name().eq(&s.name))
            .first()
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if existing.is_none() {
            SavedSearch::create()
                .name(&s.name)
                .query(&s.query)
                .exec(new)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
        }
    }

    // GithubThreads
    let threads = GithubThread::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for t in &threads {
        GithubThread::create()
            .github_id(&t.github_id)
            .repo(&t.repo)
            .subject_type(&t.subject_type)
            .subject_number(t.subject_number)
            .subject_title(&t.subject_title)
            .subject_url(&t.subject_url)
            .reason(&t.reason)
            .unread(t.unread)
            .updated_at(&t.updated_at)
            .our_last_seen(t.our_last_seen.clone())
            .created_at(&t.created_at)
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // Events
    let events = Event::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for e in &events {
        Event::create()
            .thread_id(e.thread_id)
            .kind(&e.kind)
            .author(e.author.clone())
            .body(e.body.clone())
            .github_id(e.github_id.clone())
            .created_at(&e.created_at)
            .fetched_at(&e.fetched_at)
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // ThreadState — note: thread_ids may differ in new DB since autoincrement
    // resets. For now, copy as-is since we migrated threads in order.
    let states = ThreadState::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for s in &states {
        ThreadState::create()
            .thread_id(s.thread_id)
            .summary(&s.summary)
            .read_up_to(s.read_up_to)
            .has_follow_up(s.has_follow_up)
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // MyQueue
    let queue = MyQueue::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for q in &queue {
        MyQueue::create()
            .scope(&q.scope)
            .reason(&q.reason)
            .auto_managed(q.auto_managed)
            .dismissed(q.dismissed)
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // GithubSubjects
    let subjects = GithubSubject::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for s in &subjects {
        GithubSubject::create()
            .repo(&s.repo)
            .number(s.number)
            .status(&s.status)
            .author(s.author.clone())
            .labels(&s.labels)
            .draft(s.draft)
            .assignees(&s.assignees)
            .fetched_at(&s.fetched_at)
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // ActivityLog — nice to have but not critical
    let logs = ActivityLog::all()
        .exec(old)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for l in &logs {
        ActivityLog::create()
            .timestamp(&l.timestamp)
            .action(&l.action)
            .scope(l.scope.clone())
            .detail(l.detail.clone())
            .exec(new)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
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
