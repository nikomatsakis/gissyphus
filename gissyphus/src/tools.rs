use toasty::Db;

use crate::db::{ActivityLog, Note};

/// Save or update a note at the given scope.
pub async fn save_note(
    db: &mut Db,
    scope: &str,
    summary: &str,
    details: &str,
) -> anyhow::Result<Note> {
    let now = chrono::Utc::now().to_rfc3339();

    let existing = Note::filter(Note::fields().scope().eq(scope))
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let note = if let Some(mut note) = existing {
        note.update()
            .summary(summary)
            .details(details)
            .updated_at(&now)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        Note::get_by_id(db, &note.id)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?
    } else {
        Note::create()
            .scope(scope)
            .summary(summary)
            .details(details)
            .created_at(&now)
            .updated_at(&now)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?
    };

    ActivityLog::create()
        .timestamp(&now)
        .action("noted")
        .scope(scope)
        .detail(summary)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(note)
}

/// Get the note at an exact scope.
pub async fn get_notes(db: &mut Db, scope: &str) -> anyhow::Result<Option<Note>> {
    Note::filter(Note::fields().scope().eq(scope))
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

/// Delete the note at an exact scope.
pub async fn delete_notes(db: &mut Db, scope: &str) -> anyhow::Result<()> {
    Note::filter(Note::fields().scope().eq(scope))
        .delete()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}

/// Get all notes.
pub async fn list_notes(db: &mut Db) -> anyhow::Result<Vec<Note>> {
    Note::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

/// List all github threads (for ls command).
pub async fn list_threads(db: &mut Db) -> anyhow::Result<Vec<crate::db::GithubThread>> {
    crate::db::GithubThread::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}
