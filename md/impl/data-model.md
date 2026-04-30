# Data Model

All models are defined in `db/v7.rs` using `#[derive(toasty::Model)]`. Database is SQLite via Toasty, stored at `~/.local/share/gissyphus/gissyphus.db`.

## Tables

### github_threads

Mirrors GitHub notification data. One row per notification thread ever seen (append-only, updated on re-notification). Also created for queue-only items (synthetic `github_id` like `queue:owner/repo#N`).

| Column | Type | Notes |
|--------|------|-------|
| id | i32 (auto) | PK |
| github_id | String (unique) | Notification thread ID or synthetic |
| repo | String | `owner/repo` |
| subject_type | String | `Issue`, `PullRequest`, `Commit` |
| subject_number | Option\<i32\> | Issue/PR number (null for commits) |
| subject_title | String | |
| subject_url | String | GitHub API URL |
| reason | String | Notification reason |
| unread | bool | GitHub's unread flag |
| updated_at | String | Last activity (RFC 3339) |
| our_last_seen | Option\<String\> | When we last fetched detail |
| created_at | String | When we first saw it |

### events

Individual activities fetched on demand via `show`. Deduped by `github_id`.

| Column | Type | Notes |
|--------|------|-------|
| id | i32 (auto) | PK, chronological order assumed |
| thread_id | i32 | FK to github_threads |
| kind | String | `comment`, `review_comment`, `review` |
| author | Option\<String\> | |
| body | Option\<String\> | |
| github_id | Option\<String\> | For dedup |
| created_at | String | When it happened on GitHub |
| fetched_at | String | When we fetched it |

### github_subjects

PR/issue metadata. Auto-fetched during sync (when `updated_at` changes) and show (when missing).

| Column | Type | Notes |
|--------|------|-------|
| repo | String | `owner/repo` |
| number | i32 | |
| status | String | `open`, `closed`, `merged` |
| author | Option\<String\> | |
| labels | String | JSON array of label names |
| draft | bool | |
| assignees | String | JSON array of logins |
| fetched_at | String | |

### thread_state

Per-thread triage state. Created lazily on first triage action.

| Column | Type | Notes |
|--------|------|-------|
| thread_id | i32 | FK to github_threads |
| summary | String | Agent's one-liner triage status |
| read_up_to | Option\<i32\> | Event ID waterline |
| has_follow_up | bool | User needs to take action |
| snoozed_until | Option\<String\> | Hidden from ls until this time (RFC 3339) |

`read_up_to` is an event ID waterline: events with `id > read_up_to` are "unread". This works because event auto-increment IDs reflect chronological order (events are only inserted during forward-moving fetches).

### my_queue

The agent's curated attention list.

| Column | Type | Notes |
|--------|------|-------|
| scope | String | e.g. `github:rust-lang/rust#123` |
| reason | String | Search name, `notification`, or custom |
| auto_managed | bool | true = sync manages lifecycle |
| dismissed | bool | Hidden but not deleted |

### saved_searches

Named GitHub search queries that feed the queue during sync.

| Column | Type | Notes |
|--------|------|-------|
| name | String (unique) | e.g. `assigned`, `fcp_pending` |
| query | String | GitHub search query |

### notes

Scoped agent memory. One note per scope.

| Column | Type | Notes |
|--------|------|-------|
| scope | String (unique) | Hierarchical scope |
| summary | String | One-liner |
| details | String | Longer context |
| created_at, updated_at | String | |

### activity_log

Breadcrumb trail of agent actions.

| Column | Type | Notes |
|--------|------|-------|
| timestamp | String | |
| action | String | `viewed`, `noted`, etc. |
| scope | Option\<String\> | |
| detail | Option\<String\> | |

## Scope conventions

Hierarchical strings with delimiters `/` and `#`:

```
global
github:rust-lang
github:rust-lang/rust
github:rust-lang/rust#123
```

Scope matching is delimiter-aware: `github:rust-lang` matches `github:rust-lang/rust#123` but not `github:rust-lang-ci/foo`.

Designed to be source-agnostic. Future sources would use different prefixes (e.g. `zulip:stream/topic`).
