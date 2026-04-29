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

/// Result from query_activity.
#[derive(Debug, serde::Serialize)]
pub struct ActivityItem {
    pub repo: String,
    pub subject_type: String,
    pub subject_number: Option<i32>,
    pub subject_title: String,
    pub reason: String,
    pub unread: bool,
    pub updated_at: String,
    pub note_summary: Option<String>,
}

/// Convert a GithubThread to its scope string: `github:owner/repo#number`
fn thread_scope(t: &crate::db::GithubThread) -> String {
    match t.subject_number {
        Some(n) => format!("github:{}#{}", t.repo, n),
        None => format!("github:{}", t.repo),
    }
}

/// Check if a thread's scope matches a scope prefix using delimiter-aware matching.
/// Delimiters are `/` and `#`.
/// `github:rust-lang` matches `github:rust-lang/rust#123` but not `github:rust-lang-ci/foo`.
fn scope_matches(thread_scope: &str, prefix: &str) -> bool {
    if thread_scope == prefix {
        return true;
    }
    if !thread_scope.starts_with(prefix) {
        return false;
    }
    // The character right after the prefix must be a delimiter
    let next_char = thread_scope.as_bytes().get(prefix.len());
    matches!(next_char, Some(b'/' | b'#'))
}

/// Query activity: list threads with optional scope filtering, joined with note summaries.
pub async fn query_activity(db: &mut Db, scope: Option<&str>) -> anyhow::Result<Vec<ActivityItem>> {
    let threads = list_threads(db).await?;
    let notes = list_notes(db).await?;

    // Build a map of scope -> summary for quick lookup
    let note_map: std::collections::HashMap<&str, &str> = notes
        .iter()
        .map(|n| (n.scope.as_str(), n.summary.as_str()))
        .collect();

    let mut items = Vec::new();
    for t in &threads {
        let ts = thread_scope(t);
        if let Some(prefix) = scope {
            if !scope_matches(&ts, prefix) {
                continue;
            }
        }
        items.push(ActivityItem {
            repo: t.repo.clone(),
            subject_type: t.subject_type.clone(),
            subject_number: t.subject_number,
            subject_title: t.subject_title.clone(),
            reason: t.reason.clone(),
            unread: t.unread,
            updated_at: t.updated_at.clone(),
            note_summary: note_map.get(ts.as_str()).map(|s| s.to_string()),
        });
    }
    Ok(items)
}
