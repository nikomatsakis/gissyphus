use std::path::Path;

use toasty::Db;
use toasty_driver_sqlite::Sqlite;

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

/// Open (or create) the database at the given path.
pub async fn open(path: &Path) -> anyhow::Result<Db> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let is_new = !path.exists();
    let driver = Sqlite::open(path);
    let db = Db::builder()
        .models(toasty::models!(Note, ActivityLog))
        .build(driver)
        .await
        .map_err(|e| anyhow::anyhow!("failed to open database: {e}"))?;
    if is_new {
        db.push_schema()
            .await
            .map_err(|e| anyhow::anyhow!("failed to create schema: {e}"))?;
    }
    Ok(db)
}
