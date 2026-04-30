use toasty::Db;

use crate::db::{GithubSubject, GithubThread, MyQueue, SavedSearch};
use crate::github::{self, NotificationThread};

/// Run one sync cycle: poll notifications and sync the queue.
pub async fn sync_once(db: &mut Db, base_url: &str, progress: impl Fn(&str)) -> anyhow::Result<()> {
    progress("Polling notifications...");
    let threads = github::poll_notifications(base_url).await?;
    progress(&format!("Got {} notifications", threads.len()));
    for (i, t) in threads.iter().enumerate() {
        let needs_subject_refresh = check_needs_subject_refresh(db, &t).await?;
        upsert_thread(db, &t).await?;
        if needs_subject_refresh {
            progress(&format!(
                "  [{}/{}] Fetching metadata for {}/{}",
                i + 1,
                threads.len(),
                t.repo,
                t.subject_number.map(|n| n.to_string()).unwrap_or_default()
            ));
            refresh_subject(db, base_url, &t).await?;
        }
    }
    progress("Syncing queue (assignments + review requests)...");
    sync_queue(db, base_url, &progress).await?;
    progress("Sync complete.");
    Ok(())
}

/// Check if the thread's updated_at differs from what we have stored.
async fn check_needs_subject_refresh(db: &mut Db, t: &NotificationThread) -> anyhow::Result<bool> {
    // Only fetch subjects for PRs and Issues
    if t.subject_type != "PullRequest" && t.subject_type != "Issue" {
        return Ok(false);
    }

    let existing = GithubThread::filter(GithubThread::fields().github_id().eq(&t.github_id))
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    match existing {
        None => Ok(true), // New thread, always fetch
        Some(row) => Ok(row.updated_at != t.updated_at),
    }
}

/// Fetch and upsert subject metadata for a thread.
async fn refresh_subject(
    db: &mut Db,
    base_url: &str,
    t: &NotificationThread,
) -> anyhow::Result<()> {
    let number = match t.subject_number {
        Some(n) => n,
        None => return Ok(()),
    };
    let (owner, repo) = t
        .repo
        .split_once('/')
        .ok_or_else(|| anyhow::anyhow!("invalid repo: {}", t.repo))?;

    let meta = match t.subject_type.as_str() {
        "PullRequest" => github::fetch_pull_request(base_url, owner, repo, number).await?,
        "Issue" => github::fetch_issue(base_url, owner, repo, number).await?,
        _ => return Ok(()),
    };

    upsert_subject(db, &t.repo, number, &meta).await
}

pub async fn upsert_subject(
    db: &mut Db,
    repo: &str,
    number: i32,
    meta: &github::SubjectMetadata,
) -> anyhow::Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let labels_json = serde_json::to_string(&meta.labels)?;
    let assignees_json = serde_json::to_string(&meta.assignees)?;

    let existing = GithubSubject::filter(
        GithubSubject::fields()
            .repo()
            .eq(repo)
            .and(GithubSubject::fields().number().eq(number)),
    )
    .first()
    .exec(db)
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))?;

    if let Some(mut row) = existing {
        row.update()
            .status(&meta.status)
            .author(meta.author.clone())
            .labels(&labels_json)
            .draft(meta.draft)
            .assignees(&assignees_json)
            .fetched_at(&now)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    } else {
        GithubSubject::create()
            .repo(repo)
            .number(number)
            .status(&meta.status)
            .author(meta.author.clone())
            .labels(&labels_json)
            .draft(meta.draft)
            .assignees(&assignees_json)
            .fetched_at(&now)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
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

/// Sync the "blocked on me" queue from GitHub search API.
/// Replaces all existing queue items with fresh results.
async fn sync_queue(db: &mut Db, base_url: &str, progress: &impl Fn(&str)) -> anyhow::Result<()> {
    // Delete all existing queue items
    MyQueue::all()
        .delete()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // Fetch assignments and review requests
    let searches = SavedSearch::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    for search in &searches {
        let items = github::search_issues(base_url, &search.query).await?;
        progress(&format!("  {}: {} items", search.name, items.len()));
        for item in items {
            let labels_json = serde_json::to_string(&item.labels)?;
            MyQueue::create()
                .repo(&item.repo)
                .number(item.number)
                .title(&item.title)
                .kind(&item.kind)
                .reason(&search.name)
                .status(&item.status)
                .author(item.author.clone())
                .labels(&labels_json)
                .updated_at(&item.updated_at)
                .exec(db)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;

            // Ensure a github_threads row exists so show/triage commands work
            ensure_thread_for_queue_item(db, &item, &search.name).await?;
        }
    }

    Ok(())
}

/// Ensure a github_threads row exists for a queue item.
/// Uses a synthetic github_id since search results don't have notification IDs.
async fn ensure_thread_for_queue_item(
    db: &mut Db,
    item: &github::SearchItem,
    reason: &str,
) -> anyhow::Result<()> {
    // Check if a thread already exists for this repo+number
    let existing = GithubThread::filter(
        GithubThread::fields()
            .repo()
            .eq(&item.repo)
            .and(GithubThread::fields().subject_number().eq(item.number)),
    )
    .first()
    .exec(db)
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))?;

    if existing.is_some() {
        return Ok(());
    }

    let now = chrono::Utc::now().to_rfc3339();
    let synthetic_id = format!("queue:{}#{}", item.repo, item.number);
    GithubThread::create()
        .github_id(&synthetic_id)
        .repo(&item.repo)
        .subject_type(&item.kind)
        .subject_number(Some(item.number))
        .subject_title(&item.title)
        .subject_url("")
        .reason(reason)
        .unread(false)
        .updated_at(&item.updated_at)
        .created_at(&now)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(())
}
