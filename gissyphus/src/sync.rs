use toasty::Db;

use crate::db::GithubThread;
use crate::github::{self, NotificationThread};

/// Run one sync cycle: poll notifications and upsert into the database.
pub async fn sync_once(db: &mut Db, base_url: &str, token: &str) -> anyhow::Result<()> {
    let threads = github::poll_notifications(base_url, token).await?;
    for t in threads {
        upsert_thread(db, &t).await?;
    }
    Ok(())
}

async fn upsert_thread(db: &mut Db, t: &NotificationThread) -> anyhow::Result<()> {
    let existing = GithubThread::filter(GithubThread::fields().github_id().eq(&t.github_id))
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    if let Some(mut row) = existing {
        row.update()
            .subject_title(&t.subject_title)
            .subject_url(&t.subject_url)
            .reason(&t.reason)
            .unread(t.unread)
            .updated_at(&t.updated_at)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    } else {
        let now = chrono::Utc::now().to_rfc3339();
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
            .created_at(&now)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}
