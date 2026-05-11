use std::collections::HashSet;

use toasty::Db;

use crate::db::{GithubSubject, GithubThread, MyQueue, SavedSearch};
use crate::github::{self, NotificationThread};

/// Run one sync cycle: poll notifications and sync the queue.
pub async fn sync_once(db: &mut Db, base_url: &str, progress: impl Fn(&str)) -> anyhow::Result<()> {
    progress("Polling notifications...");
    let threads = github::poll_notifications(base_url).await?;
    progress(&format!("Got {} notifications", threads.len()));
    for (i, t) in threads.iter().enumerate() {
        if t.archived {
            continue;
        }
        let needs_subject_refresh = check_needs_subject_refresh(db, t).await?;
        upsert_thread(db, t).await?;
        if needs_subject_refresh {
            progress(&format!(
                "  [{}/{}] Fetching metadata for {}/{}",
                i + 1,
                threads.len(),
                t.repo,
                t.subject_number.map(|n| n.to_string()).unwrap_or_default()
            ));
            refresh_subject(db, base_url, t).await?;
        }
    }

    // Add unread notifications to the queue
    for t in &threads {
        if t.unread && !t.archived {
            if let Some(n) = t.subject_number {
                let scope = format!("github:{}#{n}", t.repo);
                upsert_queue_item(db, &scope, "notification", true).await?;
            }
        }
    }

    progress("Syncing queue searches...");
    sync_queue_searches(db, base_url, &progress).await?;
    progress("Sync complete.");
    Ok(())
}

/// Upsert a queue item. If it already exists with the same scope+reason,
/// preserve dismissed flag. Never overwrites agent-managed items.
pub async fn upsert_queue_item(
    db: &mut Db,
    scope: &str,
    reason: &str,
    auto_managed: bool,
) -> anyhow::Result<()> {
    let existing = MyQueue::filter(
        MyQueue::fields()
            .scope()
            .eq(scope)
            .and(MyQueue::fields().reason().eq(reason)),
    )
    .first()
    .exec(db)
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))?;

    if existing.is_some() {
        return Ok(()); // Already exists, don't touch it
    }

    MyQueue::create()
        .scope(scope)
        .reason(reason)
        .auto_managed(auto_managed)
        .dismissed(false)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}

/// Sync saved searches into the queue. Adds new items, prunes stale auto items.
async fn sync_queue_searches(
    db: &mut Db,
    base_url: &str,
    progress: &impl Fn(&str),
) -> anyhow::Result<()> {
    let searches = SavedSearch::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    for search in &searches {
        let items = github::search_issues(base_url, &search.query).await?;
        progress(&format!("  {}: {} items", search.name, items.len()));

        // Track which scopes this search returned
        let mut current_scopes = HashSet::new();

        for item in &items {
            let scope = format!("github:{}#{}", item.repo, item.number);
            current_scopes.insert(scope.clone());

            // Ensure a github_threads row exists
            ensure_thread_for_search_item(db, item, &search.name).await?;

            // Upsert into queue
            upsert_queue_item(db, &scope, &search.name, true).await?;
        }

        // Prune auto-managed items for this search that are no longer in results
        let all_queue = MyQueue::all()
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        for item in all_queue {
            if item.reason == search.name
                && item.auto_managed
                && !current_scopes.contains(&item.scope)
            {
                MyQueue::filter(
                    MyQueue::fields()
                        .scope()
                        .eq(&item.scope)
                        .and(MyQueue::fields().reason().eq(&item.reason)),
                )
                .delete()
                .exec(db)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            }
        }
    }

    Ok(())
}

// --- GitHub-specific helpers (unchanged) ---

async fn check_needs_subject_refresh(db: &mut Db, t: &NotificationThread) -> anyhow::Result<bool> {
    if t.subject_type != "PullRequest" && t.subject_type != "Issue" {
        return Ok(false);
    }
    let existing = GithubThread::filter(GithubThread::fields().github_id().eq(&t.github_id))
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    match existing {
        None => Ok(true),
        Some(row) => Ok(row.updated_at != t.updated_at),
    }
}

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

/// Ensure a github_threads row exists for a search result item.
async fn ensure_thread_for_search_item(
    db: &mut Db,
    item: &github::SearchItem,
    reason: &str,
) -> anyhow::Result<()> {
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

    if existing.is_none() {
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
    }

    // Always upsert subject metadata from search results
    let meta = github::SubjectMetadata {
        status: item.status.clone(),
        author: item.author.clone(),
        labels: item.labels.clone(),
        draft: false,
        assignees: vec![],
    };
    upsert_subject(db, &item.repo, item.number, &meta).await?;

    Ok(())
}
