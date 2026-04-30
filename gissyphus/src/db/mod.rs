pub mod v7;

// Current schema — all other code uses these types via `db::Note`, etc.
pub use v7::*;

use std::path::Path;

use toasty::Db;
use toasty_driver_sqlite::Sqlite;

/// Current schema version.
const SCHEMA_VERSION: i32 = 7;

/// Table name prefix for the current version.
/// v7 uses no prefix (legacy). Future versions use "v8_", "v9_", etc.
/// When v8 is introduced, change this to "v8_" and add migration from
/// unprefixed tables.
const TABLE_PREFIX: &str = "";

/// Open (or create) the database at the given path.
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
            // v7 is the first version with valuable user data.
            // Older versions: nuke and recreate.
            // v7+: when v8 is introduced, this is where we'd call
            // migrate_v7_to_v8() using table prefixes.
            if from_version < 7 {
                tracing::info!(from = from_version, "pre-v7 DB, recreating");
                drop_all_tables(path)?;
                create_fresh(path).await?;
            } else {
                // Future: migrate_v7_to_v8, etc.
                // For now, this shouldn't happen (we're on v7).
                tracing::warn!(
                    from = from_version,
                    to = SCHEMA_VERSION,
                    "unknown version, recreating"
                );
                drop_all_tables(path)?;
                create_fresh(path).await?;
            }
        }
    }

    build_db(path, TABLE_PREFIX).await
}

/// Build a Db with a given table name prefix.
pub async fn build_db(path: &Path, prefix: &str) -> anyhow::Result<Db> {
    let driver = Sqlite::open(path);
    let mut builder = Db::builder();
    if !prefix.is_empty() {
        builder.table_name_prefix(prefix);
    }
    builder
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

async fn create_fresh(path: &Path) -> anyhow::Result<()> {
    let db = build_db(path, TABLE_PREFIX).await?;
    db.push_schema()
        .await
        .map_err(|e| anyhow::anyhow!("failed to create schema: {e}"))?;
    set_version(path)?;
    seed_default_searches(&db).await?;
    Ok(())
}

/// Drop all non-system tables (for pre-v7 nuke-and-recreate).
fn drop_all_tables(path: &Path) -> anyhow::Result<()> {
    let conn = rusqlite::Connection::open(path)?;
    let tables: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")?
        .query_map([], |row| row.get(0))?
        .filter_map(|r| r.ok())
        .collect();
    for table in tables {
        conn.execute_batch(&format!("DROP TABLE IF EXISTS [{table}]"))?;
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
