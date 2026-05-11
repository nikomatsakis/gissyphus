use std::collections::HashSet;

use toasty::Db;

use crate::db::{
    ActivityLog, Event, GithubSubject, GithubThread, MyQueue, Note, SavedSearch, ThreadState,
};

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

/// Get notes at a scope and all ancestor scopes.
/// e.g. `github:rust-lang/rust#123` checks that scope, then
/// `github:rust-lang/rust`, `github:rust-lang`, and `global`.
pub async fn get_notes_with_parents(db: &mut Db, scope: &str) -> anyhow::Result<Vec<Note>> {
    let scopes = ancestor_scopes(scope);
    let all_notes = list_notes(db).await?;
    Ok(all_notes
        .into_iter()
        .filter(|n| scopes.iter().any(|s| s == &n.scope))
        .collect())
}

/// Return a scope and all its ancestors.
fn ancestor_scopes(scope: &str) -> Vec<String> {
    let mut scopes = vec![scope.to_string()];
    let mut s = scope.to_string();
    // Walk up: strip after last `#`, then last `/`
    for delim in ['#', '/', ':'] {
        if let Some(pos) = s.rfind(delim) {
            s = s[..pos].to_string();
            scopes.push(s.clone());
        }
    }
    if !scopes.iter().any(|s| s == "global") {
        scopes.push("global".to_string());
    }
    scopes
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
    pub new_event_count: usize,
    pub note_summary: Option<String>,
    pub subject_status: Option<String>,
    pub labels: Vec<String>,
    pub unread_events: usize,
    pub has_follow_up: bool,
    pub triage_summary: Option<String>,
    pub queue_reasons: Vec<String>,
    /// True if this item came from a notification thread (vs queue-only)
    pub from_notification: bool,
    pub snoozed_until: Option<String>,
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

/// Query activity: list threads with optional scope/since filtering, joined with note summaries.
pub async fn query_activity(
    db: &mut Db,
    scope: Option<&str>,
    since: Option<&str>,
) -> anyhow::Result<Vec<ActivityItem>> {
    let threads = list_threads(db).await?;
    let notes = list_notes(db).await?;
    let events = Event::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let subjects = GithubSubject::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let states = ThreadState::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let queue = MyQueue::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    let note_map: std::collections::HashMap<&str, &str> = notes
        .iter()
        .map(|n| (n.scope.as_str(), n.summary.as_str()))
        .collect();

    let subject_map: std::collections::HashMap<(&str, i32), &GithubSubject> = subjects
        .iter()
        .map(|s| ((s.repo.as_str(), s.number), s))
        .collect();

    let state_map: std::collections::HashMap<i32, &ThreadState> =
        states.iter().map(|s| (s.thread_id, s)).collect();

    // Build queue map: scope → list of non-dismissed reasons
    let mut queue_map: std::collections::HashMap<&str, Vec<&str>> =
        std::collections::HashMap::new();
    for q in &queue {
        if !q.dismissed {
            queue_map
                .entry(q.scope.as_str())
                .or_default()
                .push(&q.reason);
        }
    }

    let mut items = Vec::new();
    for t in &threads {
        if let Some(since) = since {
            if t.updated_at.as_str() <= since {
                continue;
            }
        }
        let ts = thread_scope(t);
        if let Some(prefix) = scope {
            if !scope_matches(&ts, prefix) {
                continue;
            }
        }
        // Count events newer than our_last_seen
        let new_event_count = events
            .iter()
            .filter(|e| {
                e.thread_id == t.id
                    && t.our_last_seen
                        .as_ref()
                        .is_none_or(|seen| e.created_at.as_str() > seen.as_str())
            })
            .count();
        let subject = t
            .subject_number
            .and_then(|n| subject_map.get(&(t.repo.as_str(), n)));
        let state = state_map.get(&t.id);
        let read_up_to = state.and_then(|s| s.read_up_to);
        let unread_events = count_unread(&events, t.id, read_up_to);
        // If we've never inspected this thread (no state or no read_up_to)
        // and GitHub says it's unread, treat it as having at least 1 unread event.
        let unread_events = if unread_events == 0 && t.unread && read_up_to.is_none() {
            1
        } else {
            unread_events
        };
        let queue_reasons: Vec<String> = queue_map
            .get(ts.as_str())
            .map(|reasons| reasons.iter().map(|r| r.to_string()).collect())
            .unwrap_or_default();
        items.push(ActivityItem {
            repo: t.repo.clone(),
            subject_type: t.subject_type.clone(),
            subject_number: t.subject_number,
            subject_title: t.subject_title.clone(),
            reason: t.reason.clone(),
            unread: t.unread,
            updated_at: t.updated_at.clone(),
            new_event_count,
            note_summary: note_map.get(ts.as_str()).map(|s| s.to_string()),
            subject_status: subject.map(|s| s.status.clone()),
            labels: subject
                .and_then(|s| serde_json::from_str(&s.labels).ok())
                .unwrap_or_default(),
            unread_events,
            has_follow_up: state.is_some_and(|s| s.has_follow_up),
            triage_summary: state
                .filter(|s| !s.summary.is_empty())
                .map(|s| s.summary.clone()),
            queue_reasons,
            from_notification: true,
            snoozed_until: state.and_then(|s| s.snoozed_until.clone()),
        });
    }

    // Add queue items that don't have a matching notification thread
    let seen_scopes: HashSet<String> = items
        .iter()
        .filter_map(|i| i.subject_number.map(|n| format!("github:{}#{n}", i.repo)))
        .collect();

    for q in &queue {
        if q.dismissed {
            continue;
        }
        if seen_scopes.contains(&q.scope) {
            continue;
        }
        if let Some(prefix) = scope {
            if !scope_matches(&q.scope, prefix) {
                continue;
            }
        }
        // Look up thread data if available
        if let Some((owner, repo, number)) = parse_thread_scope(&q.scope) {
            let full_repo = format!("{owner}/{repo}");
            let thread = threads
                .iter()
                .find(|t| t.repo == full_repo && t.subject_number == Some(number));
            if let Some(t) = thread {
                if let Some(since) = since {
                    if t.updated_at.as_str() <= since {
                        continue;
                    }
                }
                let subject = subject_map.get(&(t.repo.as_str(), number));
                items.push(ActivityItem {
                    repo: t.repo.clone(),
                    subject_type: t.subject_type.clone(),
                    subject_number: Some(number),
                    subject_title: t.subject_title.clone(),
                    reason: q.reason.clone(),
                    unread: false,
                    updated_at: t.updated_at.clone(),
                    new_event_count: 0,
                    note_summary: note_map.get(q.scope.as_str()).map(|s| s.to_string()),
                    subject_status: subject.map(|s| s.status.clone()),
                    labels: subject
                        .and_then(|s| serde_json::from_str(&s.labels).ok())
                        .unwrap_or_default(),
                    unread_events: 0,
                    has_follow_up: false,
                    triage_summary: None,
                    queue_reasons: queue_map
                        .get(q.scope.as_str())
                        .map(|reasons| reasons.iter().map(|r| r.to_string()).collect())
                        .unwrap_or_default(),
                    from_notification: false,
                    snoozed_until: None,
                });
            }
        }
    }

    Ok(items)
}

/// Result from get_thread_detail.
#[derive(Debug, serde::Serialize)]
pub struct ThreadDetail {
    pub repo: String,
    pub subject_type: String,
    pub subject_number: Option<i32>,
    pub subject_title: String,
    pub reason: String,
    pub unread: bool,
    pub updated_at: String,
    pub subject_status: Option<String>,
    pub note: Option<NoteDetail>,
    pub events: Vec<EventDetail>,
}

#[derive(Debug, serde::Serialize)]
pub struct NoteDetail {
    pub summary: String,
    pub details: String,
}

#[derive(Debug, serde::Serialize)]
pub struct EventDetail {
    pub kind: String,
    pub author: Option<String>,
    pub body: Option<String>,
    pub github_id: Option<String>,
    pub created_at: String,
}

/// Parse a scope like `github:owner/repo#123` into (owner, repo, number).
fn parse_thread_scope(scope: &str) -> Option<(&str, &str, i32)> {
    let rest = scope.strip_prefix("github:")?;
    let (repo_part, num_str) = rest.rsplit_once('#')?;
    let (owner, repo) = repo_part.split_once('/')?;
    let number = num_str.parse().ok()?;
    Some((owner, repo, number))
}

/// Get full detail for a thread. Fetches comments from GitHub if stale.
pub async fn get_thread_detail(
    db: &mut Db,
    scope: &str,
    github_base_url: &str,
) -> anyhow::Result<ThreadDetail> {
    let (owner, repo, number) = parse_thread_scope(scope)
        .ok_or_else(|| anyhow::anyhow!("invalid thread scope: {scope}"))?;

    let full_repo = format!("{owner}/{repo}");

    // Find the thread in DB
    let thread = GithubThread::filter(
        GithubThread::fields()
            .repo()
            .eq(&full_repo)
            .and(GithubThread::fields().subject_number().eq(number)),
    )
    .first()
    .exec(db)
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))?
    .ok_or_else(|| anyhow::anyhow!("thread not found: {scope}"))?;

    let now = chrono::Utc::now().to_rfc3339();

    // Check staleness: fetch if our_last_seen is None or thread.updated_at > our_last_seen
    let stale = thread
        .our_last_seen
        .as_ref()
        .is_none_or(|seen| thread.updated_at > *seen);

    if stale {
        let mut all_comments =
            crate::github::fetch_issue_comments(github_base_url, owner, repo, number).await?;

        // For PRs, also fetch review comments and reviews
        if thread.subject_type == "PullRequest" {
            let review_comments =
                crate::github::fetch_review_comments(github_base_url, owner, repo, number).await?;
            let reviews =
                crate::github::fetch_reviews(github_base_url, owner, repo, number).await?;
            all_comments.extend(review_comments);
            // Only include reviews that have a non-empty body
            all_comments.extend(reviews.into_iter().filter(|r| !r.body.is_empty()));
        }

        for c in &all_comments {
            // Check if event already exists (dedup by github_id)
            let existing = Event::filter(Event::fields().github_id().eq(Some(c.github_id.clone())))
                .first()
                .exec(db)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;

            if existing.is_none() {
                Event::create()
                    .thread_id(thread.id)
                    .kind(&c.kind)
                    .author(c.author.clone())
                    .body(c.body.clone())
                    .github_id(c.github_id.clone())
                    .created_at(&c.created_at)
                    .fetched_at(&now)
                    .exec(db)
                    .await
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
            }
        }

        // Update our_last_seen
        let mut thread = GithubThread::get_by_id(db, &thread.id)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        thread
            .update()
            .our_last_seen(Some(now.clone()))
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }

    // Load events for this thread
    let events = Event::filter(Event::fields().thread_id().eq(thread.id))
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // Load note for this scope
    let note = get_notes(db, scope).await?.map(|n| NoteDetail {
        summary: n.summary,
        details: n.details,
    });

    // Load or fetch subject metadata
    let subject_status = if thread.subject_type == "PullRequest" || thread.subject_type == "Issue" {
        let existing = GithubSubject::filter(
            GithubSubject::fields()
                .repo()
                .eq(&full_repo)
                .and(GithubSubject::fields().number().eq(number)),
        )
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

        // Refresh subject metadata when we have no row, or when the thread
        // has been updated since we last fetched it (status may have changed
        // — e.g. a PR getting merged or closed).
        let needs_refresh = match &existing {
            None => true,
            Some(s) => stale || s.fetched_at.as_str() < thread.updated_at.as_str(),
        };

        if needs_refresh {
            let (owner, repo) = full_repo.split_once('/').unwrap();
            let meta = match thread.subject_type.as_str() {
                "PullRequest" => {
                    crate::github::fetch_pull_request(github_base_url, owner, repo, number)
                        .await?
                }
                _ => crate::github::fetch_issue(github_base_url, owner, repo, number).await?,
            };
            let status = meta.status.clone();
            crate::sync::upsert_subject(db, &full_repo, number, &meta).await?;
            Some(status)
        } else {
            existing.map(|s| s.status)
        }
    } else {
        None
    };

    // Log "viewed" action
    ActivityLog::create()
        .timestamp(&now)
        .action("viewed")
        .scope(scope)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(ThreadDetail {
        repo: thread.repo,
        subject_type: thread.subject_type,
        subject_number: thread.subject_number,
        subject_title: thread.subject_title,
        reason: thread.reason,
        unread: thread.unread,
        updated_at: thread.updated_at,
        subject_status,
        note,
        events: events
            .iter()
            .map(|e| EventDetail {
                kind: e.kind.clone(),
                author: e.author.clone(),
                body: e.body.clone(),
                github_id: e.github_id.clone(),
                created_at: e.created_at.clone(),
            })
            .collect(),
    })
}

/// Result from get_activity_log.
#[derive(Debug, serde::Serialize)]
pub struct LogEntry {
    pub timestamp: String,
    pub action: String,
    pub scope: Option<String>,
    pub detail: Option<String>,
}

/// Get recent activity log entries.
pub async fn get_activity_log(
    db: &mut Db,
    since: Option<&str>,
    limit: usize,
) -> anyhow::Result<Vec<LogEntry>> {
    let entries = ActivityLog::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(entries
        .iter()
        .filter(|e| since.is_none_or(|s| e.timestamp.as_str() > s))
        .take(limit)
        .map(|e| LogEntry {
            timestamp: e.timestamp.clone(),
            action: e.action.clone(),
            scope: e.scope.clone(),
            detail: e.detail.clone(),
        })
        .collect())
}

/// Mark a thread as read: set read_up_to to the latest event ID.
pub async fn mark_read(db: &mut Db, scope: &str) -> anyhow::Result<String> {
    let (owner, repo, number) = parse_thread_scope(scope)
        .ok_or_else(|| anyhow::anyhow!("invalid thread scope: {scope}"))?;
    let full_repo = format!("{owner}/{repo}");

    let thread = find_thread(db, &full_repo, number).await?;

    // Find the max event ID for this thread
    let events = Event::filter(Event::fields().thread_id().eq(thread.id))
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let max_id = events.iter().map(|e| e.id).max();

    let state = get_or_create_thread_state(db, thread.id).await?;
    let mut state = ThreadState::get_by_id(db, &state.id)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    state
        .update()
        .read_up_to(max_id)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(format!("Marked read up to event {}", max_id.unwrap_or(0)))
}

/// Set or clear the follow-up flag.
pub async fn set_follow_up(db: &mut Db, scope: &str, value: bool) -> anyhow::Result<String> {
    let (owner, repo, number) = parse_thread_scope(scope)
        .ok_or_else(|| anyhow::anyhow!("invalid thread scope: {scope}"))?;
    let full_repo = format!("{owner}/{repo}");

    let thread = find_thread(db, &full_repo, number).await?;
    let state = get_or_create_thread_state(db, thread.id).await?;
    let mut state = ThreadState::get_by_id(db, &state.id)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    state
        .update()
        .has_follow_up(value)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(if value {
        "Follow-up set".to_string()
    } else {
        "Follow-up cleared".to_string()
    })
}

/// Set the per-thread triage summary.
pub async fn set_summary(db: &mut Db, scope: &str, text: &str) -> anyhow::Result<String> {
    let (owner, repo, number) = parse_thread_scope(scope)
        .ok_or_else(|| anyhow::anyhow!("invalid thread scope: {scope}"))?;
    let full_repo = format!("{owner}/{repo}");

    let thread = find_thread(db, &full_repo, number).await?;
    let state = get_or_create_thread_state(db, thread.id).await?;
    let mut state = ThreadState::get_by_id(db, &state.id)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    state
        .update()
        .summary(text)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(format!("Summary set: {text}"))
}

/// Find a thread by repo and number, or error.
async fn find_thread(db: &mut Db, full_repo: &str, number: i32) -> anyhow::Result<GithubThread> {
    GithubThread::filter(
        GithubThread::fields()
            .repo()
            .eq(full_repo)
            .and(GithubThread::fields().subject_number().eq(number)),
    )
    .first()
    .exec(db)
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))?
    .ok_or_else(|| anyhow::anyhow!("thread not found: {full_repo}#{number}"))
}

/// Get or lazily create a ThreadState for a thread.
async fn get_or_create_thread_state(db: &mut Db, thread_id: i32) -> anyhow::Result<ThreadState> {
    let existing = ThreadState::filter(ThreadState::fields().thread_id().eq(thread_id))
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    if let Some(state) = existing {
        return Ok(state);
    }

    ThreadState::create()
        .thread_id(thread_id)
        .summary("")
        .has_follow_up(false)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

/// Snooze a thread until a given time.
pub async fn snooze(db: &mut Db, scope: &str, until: &str) -> anyhow::Result<String> {
    let (owner, repo, number) = parse_thread_scope(scope)
        .ok_or_else(|| anyhow::anyhow!("invalid thread scope: {scope}"))?;
    let full_repo = format!("{owner}/{repo}");

    let thread = find_thread(db, &full_repo, number).await?;
    let state = get_or_create_thread_state(db, thread.id).await?;
    let mut state = ThreadState::get_by_id(db, &state.id)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    state
        .update()
        .snoozed_until(Some(until.to_string()))
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(format!("Snoozed until {until}"))
}

/// Remove snooze from a thread.
pub async fn unsnooze(db: &mut Db, scope: &str) -> anyhow::Result<String> {
    let (owner, repo, number) = parse_thread_scope(scope)
        .ok_or_else(|| anyhow::anyhow!("invalid thread scope: {scope}"))?;
    let full_repo = format!("{owner}/{repo}");

    let thread = find_thread(db, &full_repo, number).await?;
    let state = get_or_create_thread_state(db, thread.id).await?;
    let mut state = ThreadState::get_by_id(db, &state.id)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    state
        .update()
        .snoozed_until(None::<String>)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok("Unsnooze".to_string())
}

/// Check if a thread is currently snoozed.
pub fn is_snoozed(snoozed_until: Option<&str>) -> bool {
    match snoozed_until {
        None => false,
        Some(until) => {
            let now = chrono::Utc::now().to_rfc3339();
            until > now.as_str()
        }
    }
}

/// Count unread events for a thread (events with id > read_up_to).
pub fn count_unread(events: &[Event], thread_id: i32, read_up_to: Option<i32>) -> usize {
    events
        .iter()
        .filter(|e| e.thread_id == thread_id && read_up_to.is_none_or(|waterline| e.id > waterline))
        .count()
}

/// Clear cached events for a thread and reset our_last_seen.
pub async fn clear_cache(db: &mut Db, scope: &str) -> anyhow::Result<()> {
    let (owner, repo, number) = parse_thread_scope(scope)
        .ok_or_else(|| anyhow::anyhow!("invalid thread scope: {scope}"))?;

    let full_repo = format!("{owner}/{repo}");

    let thread = GithubThread::filter(
        GithubThread::fields()
            .repo()
            .eq(&full_repo)
            .and(GithubThread::fields().subject_number().eq(number)),
    )
    .first()
    .exec(db)
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))?
    .ok_or_else(|| anyhow::anyhow!("thread not found: {scope}"))?;

    // Delete events for this thread
    Event::filter(Event::fields().thread_id().eq(thread.id))
        .delete()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    // Reset our_last_seen
    let mut thread = GithubThread::get_by_id(db, &thread.id)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    thread
        .update()
        .our_last_seen(None::<String>)
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    Ok(())
}

/// List all events (for dump).
pub async fn list_events(db: &mut Db) -> anyhow::Result<Vec<Event>> {
    Event::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

/// List all activity log entries (for dump).
pub async fn list_activity_log(db: &mut Db) -> anyhow::Result<Vec<ActivityLog>> {
    ActivityLog::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

/// A queue item for display.
#[derive(Debug)]
pub struct QueueItem {
    pub scope: String,
    pub reason: String,
    pub auto_managed: bool,
}

/// List items in the queue (non-dismissed by default).
pub async fn list_queue(db: &mut Db, reason: Option<&str>) -> anyhow::Result<Vec<QueueItem>> {
    let items = MyQueue::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(items
        .iter()
        .filter(|q| !q.dismissed)
        .filter(|q| reason.is_none_or(|r| q.reason == r))
        .map(|q| QueueItem {
            scope: q.scope.clone(),
            reason: q.reason.clone(),
            auto_managed: q.auto_managed,
        })
        .collect())
}

/// Add an item to the queue (agent-managed).
pub async fn queue_add(db: &mut Db, scope: &str, reason: &str) -> anyhow::Result<()> {
    // If dismissed for this reason, un-dismiss it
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

    if let Some(mut item) = existing {
        item.update()
            .auto_managed(false)
            .dismissed(false)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    } else {
        MyQueue::create()
            .scope(scope)
            .reason(reason)
            .auto_managed(false)
            .dismissed(false)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}

/// Dismiss a queue item (hidden but not deleted, prevents auto re-add).
pub async fn queue_dismiss(db: &mut Db, scope: &str) -> anyhow::Result<()> {
    let items = MyQueue::filter(MyQueue::fields().scope().eq(scope))
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    for item in items {
        let mut item = MyQueue::get_by_id(db, &item.id)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        item.update()
            .dismissed(true)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}

/// Hard-remove a queue item (all reasons).
pub async fn queue_remove(db: &mut Db, scope: &str) -> anyhow::Result<()> {
    MyQueue::filter(MyQueue::fields().scope().eq(scope))
        .delete()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}

/// Add or update a saved search.
pub async fn add_saved_search(db: &mut Db, name: &str, query: &str) -> anyhow::Result<()> {
    let existing = SavedSearch::filter(SavedSearch::fields().name().eq(name))
        .first()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;

    if let Some(mut s) = existing {
        s.update()
            .query(query)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    } else {
        SavedSearch::create()
            .name(name)
            .query(query)
            .exec(db)
            .await
            .map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}

/// List all saved searches.
pub async fn list_saved_searches(db: &mut Db) -> anyhow::Result<Vec<SavedSearch>> {
    SavedSearch::all()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))
}

/// Remove a saved search by name.
pub async fn remove_saved_search(db: &mut Db, name: &str) -> anyhow::Result<()> {
    SavedSearch::filter(SavedSearch::fields().name().eq(name))
        .delete()
        .exec(db)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok(())
}
