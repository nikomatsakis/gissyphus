# Queue & Sync

## sync_once

`sync_once(db, base_url, progress)` does three things:

1. **Poll notifications** — `GET /notifications` → upsert `github_threads`. For threads with changed `updated_at`, refresh `github_subjects` metadata (compare *before* upserting, since upsert overwrites `updated_at`). Notifications from archived repos are silently skipped.

2. **Add unread notifications to queue** — for each unread notification with a subject number, upsert a queue item with `reason="notification"`, `auto_managed=true`.

3. **Run saved searches** — for each `SavedSearch`, call `GET /search/issues?q=...`, upsert queue items, create `github_threads` rows for search-only items, prune stale auto items.

The `progress` callback reports status to stderr (CLI) or is a no-op (ACP/MCP).

## Queue lifecycle

### Auto-managed items (`auto_managed=true`)

- Created by sync (notifications + saved searches)
- Removed when their source stops returning them (unassigned, PR merged, notification read)
- Can be dismissed (hidden but not deleted, prevents re-add from same reason)
- If the source stops returning the item, the dismissed entry is cleaned up. If the item reappears later, it gets a fresh entry.

### Agent-managed items (`auto_managed=false`)

- Created by `queue-add <scope> <reason>`
- Persist until explicitly removed
- Not affected by sync pruning

### Upsert behavior

`upsert_queue_item(db, scope, reason, auto_managed)` checks for an existing row with the same `(scope, reason)`. If found, it's left alone (preserving `dismissed` flag). If not found, a new row is created.

### Dismiss vs remove

- **Dismiss** (`queue-dismiss <scope>`) — sets `dismissed=true` on all queue items for that scope. Hidden from `ls` and `queue` output. Prevents auto re-add.
- **Remove** (`queue-remove <scope>`) — hard deletes all queue items for that scope.
- **Add** (`queue-add <scope> <reason>`) — if a dismissed entry exists for that scope+reason, un-dismisses it and sets `auto_managed=false`.

## Saved searches

Stored in `saved_searches` table. Defaults seeded on DB creation:
- `assigned` → `assignee:@me is:open`
- `review_requested` → `review-requested:@me is:open`

The agent can add/remove searches conversationally. Each search becomes a section in `ls` output.

During sync, for each search:
1. Run the GitHub search query
2. For each result, ensure a `github_threads` row exists (synthetic `github_id` if needed)
3. Upsert into `my_queue` with `reason=search.name`, `auto_managed=true`
4. Prune: delete auto-managed queue items for this search name that are no longer in the results

## Thread creation for search items

Search results may not have corresponding notification threads. `ensure_thread_for_search_item` creates a `github_threads` row with a synthetic `github_id` (`queue:owner/repo#N`) so that `show`, `mark-read`, and other thread-scoped commands work.
