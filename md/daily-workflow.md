# Daily Workflow

## The triage loop

1. **Sync** — `gissyphus sync` polls GitHub notifications and runs saved searches. In ACP mode this happens automatically on session start.

2. **Scan** — `gissyphus ls` shows everything organized into sections:
   - **Notifications** — threads from your GitHub inbox
   - **One section per saved search** — e.g. "assigned", "review_requested"

   Use filter flags to focus: `ls --unread`, `ls --follow-up`, `ls --status open`, `ls --section assigned`.

3. **Drill in** — `gissyphus show <scope>` shows thread detail with all comments. Each comment includes a GitHub URL.

4. **Read content** — the agent uses `present-content` to stream verbatim comment text directly to you. It doesn't summarize unless you ask.

5. **Update state** — after reviewing:
   - `mark-read <scope>` — mark all current events as read
   - `set-follow-up <scope>` — flag for action needed
   - `set-summary <scope> "waiting on review"` — one-liner triage status

## The queue

The queue is the agent's curated attention list — things you should care about right now.

Items enter automatically from:
- **Unread notifications** (reason: `notification`)
- **Saved searches** (reason: search name, e.g. `assigned`)

The agent can also add items manually:
- `queue-add <scope> <reason>` — persists until explicitly removed

**Auto-managed items** are removed when their source stops returning them (e.g. you get unassigned, a PR is merged).

**Dismissed items** stay hidden even if the search still matches. Use `queue-dismiss <scope>` to hide something irrelevant. If the underlying state changes (unassigned then re-assigned), the dismissed entry is cleaned up and a fresh one appears.

**Hard remove** with `queue-remove <scope>` deletes entirely.

## Saved searches

Default searches (seeded on first run):
- `assigned` — `assignee:@me is:open`
- `review_requested` — `review-requested:@me is:open`

Add more based on what you care about:
```
queue-search-add fcp_pending "org:rust-lang label:final-comment-period is:open"
queue-search-add my_prs "author:@me is:open is:pr"
```

Each saved search becomes a section in `ls` output and populates the queue during sync.

## Notes

Notes are persistent rules at any scope level:
```
note global "release-plz PRs are low priority"
note github:rust-lang "this org uses squash merges"
note github:rust-lang/rust#123 "waiting on benchmark results"
```

The agent checks notes before triaging. Use `notes --with-parents <scope>` to see all notes from a thread up to global in one call.

**Notes vs summaries:** Notes are durable context (rules, preferences). Summaries (`set-summary`) are per-thread triage state that changes often ("waiting on review", "merged, no action needed").
