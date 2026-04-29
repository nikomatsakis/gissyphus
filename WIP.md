# WIP — Triage workflow

Previous rounds built the data layer, CLI, MCP server, and ACP
proxy/agent modes. This round focuses on making the agent useful
for actual notification triage based on live testing feedback.

## What exists today

### Codebase layout

```
Cargo.toml                     — workspace root
gissyphus/
  Cargo.toml                   — [lib] + [[bin]]
  src/
    lib.rs                     — Gissyphus struct, run(), dispatch(), stdio helpers
    main.rs                    — logging, runtime
    config.rs                  — Cli, Command, AcpMode, ToolCommand, AgentConfig
    db.rs                      — Toasty models (GithubThread, Event, Note, ActivityLog)
    tools.rs                   — tool functions (query_activity, get_thread_detail, etc.)
    github.rs                  — gh api wrapper + reqwest fallback for tests
    sync.rs                    — sync_once (upsert notifications)
    acp.rs                     — GissyphusProxy (ConnectTo<Conductor>), PendingInit
    mcp.rs                     — single-tool MCP server, generic over role R
  tests/
    db.rs, notes.rs, sync.rs, e2e_live.rs
test-support/
  src/lib.rs                   — TestHarness
  src/fake_github.rs           — axum fixture server
  fixtures/                    — notifications.json, issue_comments.json
```

### Architecture

```
# Agent mode (primary)
Client → Gissyphus [ConductorImpl: GissyphusProxy → LLM agent]

# Proxy mode
Client → Conductor → GissyphusProxy → Agent

# Standalone MCP
MCP Client → Gissyphus MCP server
```

- `Gissyphus` struct owns `Db` + `github_base_url`
- All modules private except `config`
- GitHub API via `gh api` (real) or reqwest (tests with FakeGitHub)
- MCP: single `gissyphus` tool, input is `Vec<String>` args
- ACP proxy: syncs on session start, sends initial prompt, holds
  user prompts until initial prompt completes (PendingInit)
- Agent mode: `--trace <path>` and `--serve` for sequence diagram viewer

### CLI

```
gissyphus sync                         # poll notifications
gissyphus ls [scope] [--since TIME]    # query_activity
gissyphus show <scope>                 # get_thread_detail
gissyphus note <scope> <summary> [details]
gissyphus notes [scope]
gissyphus delete-note <scope>
gissyphus log [--since TIME] [--limit N]
gissyphus clear-cache <scope>
gissyphus dump                         # full database JSON
gissyphus acp proxy
gissyphus acp agent [--trace PATH] [--serve]
gissyphus mcp
```

### Database

Toasty + SQLite. Tables: `github_threads`, `events`, `notes`,
`activity_log`. All `i32` keys. Timestamps as RFC 3339 strings.

### Toasty quirks

- `.filter(expr)` not `.and(expr)` at query level
- `.and()` works on `Expr<bool>` (field-level)
- `push_schema()` uses `CREATE TABLE` (not `IF NOT EXISTS`)

### Commits

Round 1: `d3d3c61` → `f71cbf0` (workspace, DB, tools, sync, detail)
Round 2: restructure, MCP server, ACP proxy/agent, spec fixes, gh api
Round 3: triage workflow (this round)

## Feedback from live testing

1. **Agent summarizes when it should show raw content** — user wants
   exact messages when drilling in, summaries only at overview level.

2. **No triage workflow** — no to-do list, no way to mark things
   done, no read tracking.

3. **Priority rules not surfaced** — patterns like "release-plz PRs
   are low priority" should be in notes and visible to the agent.

4. **Missing PR/issue metadata** — can't tell if a PR is merged,
   closed, draft. Merged PR with no post-merge activity = low priority.

5. **No per-thread read tracking** — GitHub's unread flag is too
   coarse. Need per-event granularity.

## Design decisions

### Schema migration strategy

Store a `schema_version` integer in the DB. On open, if it doesn't
match the current version, nuke and recreate. All notification data
is re-fetchable from GitHub. Notes and triage state will be lost
(acceptable for now). Real migrations later when schema stabilizes.

### Database tables

Three layers, each in its own table:

**`github_threads`** — mirrors notification data (existing).

**`github_subjects`** — mirrors PR/issue metadata from the subject
endpoint. Keyed by repo + number. Fields: status (open/closed/merged),
author, labels, draft, assignees. Fetched automatically:
- During `sync`: refresh for any thread whose `updated_at` from the
  notification payload differs from the stored `github_threads.updated_at`.
  Compare *before* upserting the thread (upsert overwrites `updated_at`,
  so the old value is gone after). Concretely: in `sync_once`, load
  the existing thread first, compare timestamps, set a `needs_subject_refresh`
  flag, then upsert, then fetch subject if flagged.
- During `show`: refresh if missing or stale
The agent never explicitly fetches metadata.

**`thread_state`** — our triage state, separate from GitHub data.
Fields:
- `thread_id: i32` — FK to github_threads
- `summary: String` — freeform agent memory
- `read_up_to: Option<i32>` — event ID waterline.
  **Invariant:** event auto-increment IDs must reflect chronological
  order. This holds as long as events are only inserted during
  forward-moving fetches (comment sync, not backfill). If we ever
  backfill or insert from multiple sources, switch to `created_at`
  timestamp comparison instead.
- `has_follow_up: bool` — user needs to take action
Created lazily when the agent first triages a thread.

"Unread activity" is derived: events with `id > read_up_to`. All
event types count — the agent decides what matters.

**`events`** — individual activities (existing).

**`notes`** — scoped agent memory (existing). `get_notes` returns
exact scope only. A `notes --with-parents <scope>` variant returns
notes at the given scope and all ancestor scopes in one call
(e.g. `github:rust-lang/rust#123` → also checks `github:rust-lang/rust`,
`github:rust-lang`, and `global`). The agent sees which scope each
note belongs to, but in one round-trip instead of N calls.

**`activity_log`** — breadcrumb trail (existing).

### `ls` with filter flags

Replace the single `--since` flag with a set of composable flags:

```
gissyphus ls --unread                          # events after read_up_to
gissyphus ls --follow-up                       # has_follow_up is true
gissyphus ls --since 2025-04-28                # updated_at after TIME
gissyphus ls --status merged                   # subject status matches
gissyphus ls --label bug                       # subject has label
gissyphus ls --reason review_requested         # notification reason matches
gissyphus ls github:rust-lang --unread --follow-up
```

Multiple flags combine with AND. Scope argument is still positional
(prefix filter on the thread scope). Flags apply on top.

If flag combinatorics become painful later (e.g. needing OR), add
a `--filter` expression language then. For now, flags cover the
common cases with zero parsing code.

### `show` tool for verbatim content

A second MCP tool, only registered in ACP mode (not CLI or
standalone MCP — there's no event stream to emit into).

Architecture:
1. Proxy creates a channel pair (`tokio::sync::mpsc`)
2. Sender passed into MCP server builder, captured by `show` tool
3. Agent calls `show` with a GitHub URL (comment or issue/PR body)
4. Tool fetches content via `gh api`, sends it through the channel
5. Proxy reads from channel, emits as `session/update` chunks
6. Tool returns ack to agent ("displayed comment from @alice")

The channel is separate from `Gissyphus` — it's an ACP-only concern.

Supported URLs: issue/PR comments, issue/PR body (the OP). Expand
later as needed (review comments, commit comments, diff hunks).
Design the URL-to-endpoint mapping as a match on URL path segments
rather than hardcoded patterns, so new content types are a new
match arm, not a restructure.

### New tool commands

```
gissyphus mark-read <scope>                    # set read_up_to to latest event
gissyphus set-follow-up <scope>                # mark thread for follow-up
gissyphus clear-follow-up <scope>              # clear follow-up
gissyphus set-summary <scope> <text>           # update per-thread summary
```

### `ls` output

Per thread:
- Repo, subject number, title
- Subject status (open/merged/closed)
- Notification reason
- Unread event count (derived from read_up_to)
- Follow-up marker
- Summary one-liner
- Labels (if any)

### Prompt improvements

- At overview level: summarize topics, show triage state
- When drilling in: use `show` tool for verbatim comments
- Check parent scope notes for priority/filter rules
- Maintain triage state during conversation
- Heuristics: merged PR + no post-merge activity = low priority
- Teach the triage workflow: review → mark-read → follow-up or done
- **Summary vs notes:** `set-summary` is for per-thread triage state
  (one-liner the agent updates as it triages — "waiting on review",
  "merged, no action needed"). `note` is for persistent rules and
  context at any scope level ("release-plz PRs are low priority",
  "this repo uses squash merges"). Summary changes often; notes
  are durable.
- **Notification reason values** (for `--reason` flag and triage
  heuristics): `assign`, `author`, `comment`, `ci_activity`,
  `invitation`, `manual`, `mention`, `review_requested`,
  `security_alert`, `state_change`, `subscribed`, `team_mention`.
  Include these in the prompt so the agent knows what to pass.

## Implementation plan

### Step 1: Schema versioning

Add `schema_version` table (one row, one integer). On open: if
table doesn't exist or version doesn't match, nuke all tables and
recreate. Bump version constant for every schema change.

This replaces the current `is_new` check in `db::open` (which uses
`!path.exists()` to decide whether to `push_schema()`). The version
check subsumes that logic: fresh DB has no version table → create
everything; existing DB with wrong version → nuke and recreate;
current version → no-op. Refactor `db::open` accordingly.

Tests:
- Open fresh DB → schema created, version set
- Open DB with current version → no-op
- Open DB with old version → nuked and recreated
- Open DB with no version table → nuked and recreated

### Step 2: `github_subjects` table + auto-fetch

New Toasty model: `github_subjects` with repo, number, status
(open/closed/merged), author, labels (JSON array), draft, assignees
(JSON array). Only fetched for `PullRequest` and `Issue` subject
types (skip `Commit`, `Discussion`, etc.).

Auto-refresh: during `sync`, for threads with new activity. During
`show`, if missing or stale. Uses `gh api /repos/o/r/pulls/N` for
PRs, `/repos/o/r/issues/N` for issues.

Tests:
- Sync populates subjects for PR and Issue threads
- Sync skips Commit-type threads (no 404)
- `show` fetches subject if missing
- `ls` output includes status (open/merged/closed)
- FakeGitHub gets new endpoints for PR/issue metadata

### Step 3: `thread_state` table + triage commands

New Toasty model: `thread_state` with thread_id, summary,
read_up_to (Option<i32>), has_follow_up (bool). Created lazily.

New `ToolCommand` variants: `mark-read`, `set-follow-up`,
`clear-follow-up`, `set-summary`. Update `ls` to join thread_state
and show unread count + follow-up marker.

Tests:
- `mark-read` sets read_up_to to latest event ID
- `set-follow-up` / `clear-follow-up` toggles flag
- `set-summary` stores freeform text
- `ls` shows unread count (events after read_up_to)
- `ls` shows follow-up marker
- Thread with no state shows as fully unread

### Step 4: `show` tool for verbatim content

Second MCP tool, ACP-only. Proxy creates `mpsc` channel, passes
sender to MCP server builder. Tool fetches content via `gh api`,
sends through channel. Proxy emits as session update chunks. Tool
returns ack.

Supports: issue/PR comment URLs, issue/PR body (the OP).

Tests:
- Tool parses comment URL and fetches correct endpoint
- Tool parses issue/PR URL and fetches body
- Invalid URL returns error message (not crash)
- (ACP integration test deferred — needs ScriptedAgent or live test)

### Step 5: Filter flags for `ls`

Add `--unread`, `--follow-up`, `--status`, `--label`, `--reason`
flags to `ls`. Multiple flags combine with AND. Requires
`thread_state` (Step 3) and `github_subjects` (Step 2).

Tests:
- `ls --unread` returns only threads with events after read_up_to
- `ls --follow-up` returns only threads with has_follow_up set
- `ls --status merged` returns only merged PRs
- `ls --reason review_requested` filters by notification reason
- `ls --unread --follow-up` combines (AND)
- Unknown `--status` value returns helpful error

### Step 6: Prompt iteration

Update system prompt with:
- Triage workflow: review → mark-read → follow-up or done
- Use `show` tool for verbatim comments, don't summarize
- Check notes at thread → repo → org → global scopes
- Heuristics: merged + no post-merge activity = low priority
- Filter flags for focused queries

Test: live testing with real notifications (#[ignore] test).
