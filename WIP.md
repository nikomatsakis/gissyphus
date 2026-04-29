# WIP — Pivot to agent proxy

## The idea

Reframe gissyphus as an **agent proxy** rather than a TUI app. Instead
of driving a custom terminal UI, gissyphus wraps an underlying LLM agent
and gives it tools for querying GitHub activity and maintaining local
state. You interact with the agent conversationally through whatever
front-end you like.

The goal is to discover the right workflow experimentally — talk to the
agent, see what's useful, refine the prompts and tools over time.

## Architecture

```
┌──────────────────────────────────────────┐
│  Front-end (kiro-cli, claude-code, etc.) │
│  Talks to gissyphus over ACP            │
└──────────┬───────────────────────────────┘
           │ ACP
┌──────────▼───────────────────────────────┐
│  Gissyphus (agent proxy)                 │
│                                          │
│  ┌────────────────────────────────────┐  │
│  │ MCP tools exposed to the agent     │  │
│  │  query_activity                    │  │
│  │  get_thread_detail                 │  │
│  │  save_note / get_notes / del_notes │  │
│  │  get_activity_log                  │  │
│  └────────────────────────────────────┘  │
│                                          │
│  ┌────────────────────────────────────┐  │
│  │ Background sync                    │  │
│  │  Polls GitHub notifications API    │  │
│  │  Keeps threads table up to date    │  │
│  └────────────────────────────────────┘  │
│                                          │
│  ┌────────────────────────────────────┐  │
│  │ SQLite database                    │  │
│  │  threads, events, notes,           │  │
│  │  activity_log                      │  │
│  └────────────────────────────────────┘  │
│                                          │
│  ┌────────────────────────────────────┐  │
│  │ Underlying LLM agent               │  │
│  │  Spawned via ACP (acpr / command)  │  │
│  └────────────────────────────────────┘  │
└──────────────────────────────────────────┘
```

Gissyphus is itself an ACP-speaking agent. It can be launched from the
CLI directly (spawning the underlying agent internally) or used as an
agent that another front-end connects to.

## Database schema

SQLite via [Toasty](https://github.com/tokio-rs/toasty), stored at
`~/.local/share/gissyphus/gissyphus.db`.

### github_threads

Mirrors GitHub notification threads. Updated by background sync.

```sql
CREATE TABLE github_threads (
    id              INTEGER PRIMARY KEY,
    github_id       TEXT NOT NULL UNIQUE,
    repo            TEXT NOT NULL,          -- "rust-lang/rust"
    subject_type    TEXT NOT NULL,          -- "PullRequest", "Issue", "Commit"
    subject_number  INTEGER,               -- 12345 (NULL for commits)
    subject_title   TEXT NOT NULL,
    subject_url     TEXT NOT NULL,          -- GitHub API URL to fetch detail
    reason          TEXT NOT NULL,          -- "review_requested", "mention", etc.
    unread          BOOLEAN NOT NULL,       -- GitHub's unread flag
    updated_at      TEXT NOT NULL,          -- last activity per GitHub
    our_last_seen   TEXT,                   -- when gissyphus last fetched detail
    created_at      TEXT NOT NULL DEFAULT (datetime('now'))
);
```

### events

Individual activities fetched on demand via `get_thread_detail`.

```sql
CREATE TABLE events (
    id          INTEGER PRIMARY KEY,
    thread_id   INTEGER NOT NULL REFERENCES github_threads(id),
    kind        TEXT NOT NULL,       -- "comment", "commit", "review", "push", ...
    author      TEXT,
    body        TEXT,
    github_id   TEXT,                -- for dedup
    created_at  TEXT NOT NULL,       -- when it happened on GitHub
    fetched_at  TEXT NOT NULL DEFAULT (datetime('now'))
);
```

### notes

Agent's freeform scoped memory. Scopes are URL-like hierarchical
strings: `global`, `github:rust-lang`, `github:rust-lang/rust`,
`github:rust-lang/rust#12345`.

```sql
CREATE TABLE notes (
    id          INTEGER PRIMARY KEY,
    scope       TEXT NOT NULL UNIQUE,  -- one note per scope
    summary     TEXT NOT NULL,       -- one-liner for overview queries
    details     TEXT NOT NULL DEFAULT '',  -- longer context
    created_at  TEXT NOT NULL DEFAULT (datetime('now')),
    updated_at  TEXT NOT NULL DEFAULT (datetime('now'))
);
```

### activity_log

Automatic breadcrumb trail of what the agent has accessed and done.

```sql
CREATE TABLE activity_log (
    id          INTEGER PRIMARY KEY,
    timestamp   TEXT NOT NULL DEFAULT (datetime('now')),
    action      TEXT NOT NULL,       -- "viewed", "noted", "dismissed", ...
    scope       TEXT,                -- what was acted on
    detail      TEXT                 -- freeform context
);
```

## MCP tools

### query_activity

"What's new?" — returns threads with metadata, counts, and note
summaries. Does NOT include full comments or event bodies.

Input:
- `scope` (optional) — a `github:` scope prefix to filter by, e.g.
  `github:rust-lang` (all rust-lang repos) or
  `github:rust-lang/rust` (just that repo) or
  `github:rust-lang/rust#12345` (just that thread).
  Matches threads *under* this scope using delimiter-aware matching
  (splits on `/` and `#`), so `github:rust-lang` matches
  `github:rust-lang/rust#123` but not `github:rust-lang-ci/foo#1`.
- `since` (optional) — only threads updated after this time
- `participating` (optional, default true) — only threads where user
  is directly involved

Output per thread:
- repo, subject_type, subject_number, subject_title
- reason, unread, updated_at
- new_event_count — events since `our_last_seen`
- note_summary — the `summary` field from the most recent note for
  this thread's scope (if any)

### get_thread_detail

Full detail for a specific thread. Fetches comments/events from GitHub
if not already cached (or if stale), stores them in `events`, updates
`our_last_seen`.

Staleness rules:
- If the thread's `updated_at` (from GitHub) is newer than
  `our_last_seen`, the cache is dirty — always re-fetch.
- Otherwise, cached data is valid for a TTL (e.g. 5 minutes).
- The agent can force a re-fetch via the `clear_cache` tool.

Input:
- `scope` — e.g., `github:rust-lang/rust#12345`

Output:
- Thread metadata
- Note summary + details (from notes table)
- All events (comments, commits, reviews, etc.)
- Notes from parent scopes (repo, org, global)

Logs a "viewed" entry in `activity_log`.

### save_note

Write or update a note at a given scope.

Input:
- `scope` — e.g., `github:rust-lang/rust#12345`
- `summary` — one-liner status
- `details` — longer freeform context

If a note already exists at that exact scope, it is updated (summary
and details replaced, `updated_at` bumped). Otherwise a new note is
created.

Logs a "noted" entry in `activity_log`.

### get_notes

Read the note at a specific scope.

Input:
- `scope` — e.g., `github:rust-lang/rust#12345`

Returns the note at that exact scope (if any). Does NOT walk up
the hierarchy — a note at `github:rust-lang` is for org-level
context, not for individual threads. The agent decides when to
check parent scopes explicitly.

### delete_notes

Remove notes at a specific scope.

Input:
- `scope` — exact scope to delete

### get_activity_log

What has the agent looked at recently?

Input:
- `since` (optional) — only entries after this time
- `limit` (optional, default 50)

Returns recent activity_log entries.

### clear_cache

Force re-fetch of cached event data for a thread. Clears the
`events` rows and resets `our_last_seen` so the next
`get_thread_detail` call fetches fresh data from GitHub.

Input:
- `scope` — e.g., `github:rust-lang/rust#12345`

## Background sync

A tokio task that runs continuously:

1. Poll `GET /notifications` (respecting `X-Poll-Interval`, typically
   60s). Use `If-Modified-Since` for efficiency.
2. Upsert results into `github_threads` table.
3. That's it — content fetching happens on demand via `get_thread_detail`.

Auth: use `gh auth token` to get a GitHub token, same as the existing
architecture doc describes.

## System prompt

The system prompt tells the agent how to use the tools and how to write
good notes. Key instructions:

- You are Gissyphus, a GitHub activity assistant.
- You have tools to query GitHub activity and maintain notes.
- When the user asks "what's new", call `query_activity` and summarize
  the results. Use thread counts and your own note summaries to give a
  useful overview. If a thread looks important, call `get_thread_detail`
  to get more context before summarizing.
- When saving a note about a thread, always include:
  - **summary**: a one-liner status (shown in overviews)
  - **details**: what the user was doing, what they're waiting for,
    your assessment of whether this needs attention soon and why
- When the user drills into a thread, call `get_thread_detail` and
  present the relevant information. Update the note with current status.
- Use `get_notes` to refresh your memory about a scope before acting.
- Scopes are hierarchical: `global`, `github:org`, `github:org/repo`,
  `github:org/repo#number`.

## CLI modes

```
# ACP modes — start a listener
gissyphus acp proxy                # ACP proxy: wraps an underlying agent + injects tools
gissyphus acp agent                # ACP agent: gissyphus IS the agent (future)

# Database CLI — direct access to tool functions
gissyphus ls                       # query_activity (list active threads)
gissyphus ls github:rust-lang      # filtered by scope
gissyphus show github:rust-lang/rust#12345  # get_thread_detail
gissyphus notes                    # list all notes
gissyphus notes github:rust-lang/rust#12345  # get_notes for scope
gissyphus note github:rust-lang/rust#12345 "summary" "details"  # save_note
gissyphus log                      # recent activity_log
gissyphus dump                     # dump full database contents (JSON)
```

There is no interactive/chat mode built into gissyphus. The ACP
modes start a listener that a front-end (kiro-cli, claude-code,
etc.) connects to. The database CLI subcommands are for debugging
and scripting — they call the same functions the MCP tools use.

`gissyphus acp proxy` is the primary mode: it spawns the underlying
LLM agent (configured via `--agent` / `--command` / config file),
registers the MCP tools, and acts as an ACP proxy over stdio. The
front-end spawns gissyphus as a subprocess and talks ACP over
stdin/stdout.

## What we keep from the current code

- **`config.rs`** — `AgentConfig` enum, `Config::load()`, `Cli` struct.
  Expand `Cli` with clap subcommands but keep the config loading as-is.
- **`acp.rs`** — `run_session()`, conductor setup, `read_turn()`,
  permission auto-approve. Gut the `show_screen` tool and replace with
  new tools. Keep `ChatMessage` enum and the channel-based architecture.
  Used by `gissyphus acp proxy`.
- **`main.rs`** — logging setup, runtime creation. Replace TUI launch
  with subcommand dispatch: `acp proxy` starts the ACP listener,
  other subcommands do DB operations and exit.
- **`Cargo.toml`** — keep ACP/acpr/tokio/serde/clap/tracing deps.

## What we remove

- `src/tui.rs`, `src/tui/input.rs`, `src/tui/markdown.rs` — delete
- `ScreenUpdate` struct, `ShowScreenInput`/`ShowScreenOutput` — delete
- Deps: `ratatui`, `crossterm`, `tui-markdown`, `pulldown-cmark` — remove

## Implementation plan

### Step 1a: Workspace + test-support crate + strip TUI ✅

Completed. Committed as `d3d3c61`.

**Deviations:**
- Required `rustup update stable` to get rustc 1.95 (toasty 0.5.0 requires it; we had 1.94).
- Added `gissyphus/target` to `.gitignore` (workspace member gets its own target dir during flycheck).

### Step 1b: Database setup with Toasty ✅

Completed. Committed as `4e5a32d`.

**Deviations:**
- Used `i32` keys instead of `i64`. SQLite `AUTOINCREMENT` requires the column type to be exactly `INTEGER` (4 bytes). Toasty maps `i64` → `BIGINT`, which SQLite rejects. `i32` → `INTEGER` works.
- `push_schema()` must be called explicitly after `Db::builder().build()` — Toasty doesn't auto-create tables.
- `push_schema()` uses `CREATE TABLE` (not `IF NOT EXISTS`), so we only call it when the DB file doesn't exist yet.
- Split the crate into `[lib]` + `[[bin]]` so that `test-support` and integration tests can depend on the library.
- Renamed `Cli.command` field to `Cli.agent_command` to avoid conflict with the clap `#[command(subcommand)]` field added in step 1d.

### Step 1c: Notes MCP tools ✅

Completed (combined with 1d). Committed as `6082c0d`.

**Deviations:**
- Toasty's generated query type uses `.filter(expr)` not `.and(expr)`. The skill doc's example `Note::all().and(...)` doesn't work; correct API is `Note::filter(expr)`.
- MCP wiring test deferred — the MCP server registration in `acp.rs` will be wired when we build the ACP proxy mode (step 2c). For now, tools are tested via the CLI path.
- Added `chrono` for RFC 3339 timestamps.

### Step 1d: CLI subcommands ✅

Completed (combined with 1c). Same commit.

**Subcommands implemented:**
- `note <scope> <summary> [details]` — save/upsert a note
- `notes [scope]` — list all notes or get note at scope
- `delete-note <scope>` — delete note at scope
- `dump` — dump all notes as JSON

**Not yet implemented** (future steps):
- `acp proxy` / `acp agent` — ACP modes
- `ls [scope]` — query_activity (needs github_threads)
- `show <scope>` — get_thread_detail (needs events)
- `log` — activity log query

Convert to a workspace and strip the TUI code.

**Workspace setup:**
- Root `Cargo.toml` becomes a workspace with members `gissyphus/`
  and `test-support/`.
- Move current `Cargo.toml` and `src/` into `gissyphus/`.
- Create `test-support/Cargo.toml` (lib crate) with `tempfile`,
  `regex`, `serde_json` deps. Stub out `lib.rs` with `TestHarness`.

**Strip TUI (in `gissyphus/`):**
- `Cargo.toml` — remove `ratatui`, `crossterm`, `tui-markdown`,
  `pulldown-cmark`. Add `toasty`, `toasty-driver-sqlite`.
  Add `test-support` as dev-dependency.
- `src/main.rs` — remove `mod tui`, remove TUI channel setup.
  Remove the stderr redirect hack. For now, just a stub that
  parses CLI args and dispatches subcommands (most are no-ops
  until later steps).
- `src/acp.rs` — remove `ScreenUpdate`, `ShowScreenInput`,
  `ShowScreenOutput`, `show_screen` tool. Update `SYSTEM_PROMPT`.
  Keep the conductor, session, `read_turn`, and permission handler
  for use by `acp proxy` subcommand.
- Delete `src/tui.rs`, `src/tui/input.rs`, `src/tui/markdown.rs`.

**Test:** `cargo build --workspace` compiles.

### Step 1b: Database setup with Toasty

**New files:**
- `gissyphus/schema/` directory with Toasty schema files for `notes`
  and `activity_log` models.
- `gissyphus/src/db.rs` — generated Toasty code + helper to
  open/initialize the database. Takes a path so tests can point it
  at a temp dir.

**Files changed:**
- `gissyphus/src/main.rs` — add `mod db`, open DB on startup at
  `~/.local/share/gissyphus/gissyphus.db`.
- `gissyphus/src/config.rs` — add `--db <path>` flag to `Cli`.
  Defaults to `~/.local/share/gissyphus/gissyphus.db`. Tests pass
  a temp-dir path.
- `test-support/src/db.rs` — `test_db()` creates a `TempDir`,
  opens a Toasty DB inside it, returns both.

**Integration test** (`gissyphus/tests/notes.rs`):
```rust
#[tokio::test]
async fn create_db_and_save_note() {
    let h = TestHarness::new();
    h.run(&["note", "global", "test", ""]).await.unwrap();
    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("test"));
}
```

### Step 1c: Notes MCP tools

**New files:**
- `gissyphus/src/tools.rs` — core tool functions: `save_note`,
  `get_notes`, `delete_notes`. These are plain async functions that
  take a `Db` handle and return structured results. Both the CLI
  subcommands and the MCP handlers call these same functions.

**Files changed:**
- `gissyphus/src/acp.rs` — `run_session` takes a `Db` parameter.
  Build MCP server with the three notes tools. Each MCP handler is
  a thin wrapper: deserialize input → call the function from
  `tools.rs` → serialize output.
- `gissyphus/src/main.rs` — pass DB handle to `run_session`.
- `gissyphus/src/lib.rs` — new file. Exposes
  `pub async fn run(args: &[&str]) -> Result<String>` that parses
  args, opens DB, dispatches subcommand, returns output. Both
  `main.rs` and tests go through this.

**Integration tests** — functionality tested via CLI path
(`gissyphus/tests/notes.rs`):
```rust
#[tokio::test]
async fn notes_are_per_scope() {
    let h = TestHarness::new();
    h.run(&["note", "global", "Global pref", ""]).await.unwrap();
    h.run(&["note", "github:rust-lang", "Org note", "details"]).await.unwrap();
    h.run(&["note", "github:rust-lang/rust#123", "PR note", ""]).await.unwrap();

    // Each scope returns only its own note
    let out = h.run(&["notes", "github:rust-lang/rust#123"]).await.unwrap();
    assert!(out.contains("PR note"));
    assert!(!out.contains("Org note"));
    assert!(!out.contains("Global pref"));

    let out = h.run(&["notes", "github:rust-lang"]).await.unwrap();
    assert!(out.contains("Org note"));
    assert!(!out.contains("PR note"));
}

#[tokio::test]
async fn save_note_upserts() {
    let h = TestHarness::new();
    h.run(&["note", "global", "v1", ""]).await.unwrap();
    h.run(&["note", "global", "v2", "updated"]).await.unwrap();

    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("v2"));
    assert!(!out.contains("v1"));
}
```

**MCP wiring test** (`gissyphus/tests/mcp.rs`) — launch the MCP
server and use `rmcp` client to verify tools are accessible:
```rust
#[tokio::test]
async fn mcp_save_note_roundtrip() {
    let h = TestHarness::new();

    let server = h.start_mcp_server().await;
    let client = rmcp::Client::connect(server.endpoint()).await.unwrap();

    client.call_tool("save_note", json!({
        "scope": "global",
        "summary": "test",
        "details": "via mcp"
    })).await.unwrap();

    // Verify via CLI path
    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("test"));
}
```

### Step 1d: CLI subcommands

**Files changed:**
- `gissyphus/src/config.rs` — expand `Cli` with clap subcommands:
  ```
  #[derive(Subcommand)]
  enum Command {
      /// ACP modes
      Acp { #[command(subcommand)] mode: AcpMode },
      /// List active threads (query_activity)
      Ls { scope: Option<String> },
      /// Show thread detail
      Show { scope: String },
      /// List notes
      Notes { scope: Option<String> },
      /// Save a note
      Note { scope: String, summary: String, details: Option<String> },
      /// Show activity log
      Log { since: Option<String>, limit: Option<usize> },
      /// Dump full database as JSON
      Dump,
  }

  #[derive(Subcommand)]
  enum AcpMode {
      /// Start as ACP proxy (wraps underlying agent)
      Proxy,
      /// Start as ACP agent (future)
      Agent,
  }
  ```
- `gissyphus/src/main.rs` — dispatch on subcommand. `Acp Proxy`
  starts the ACP proxy (step 2c+). DB subcommands open the DB,
  call the same functions from `src/tools.rs`, print results, exit.

**Integration test** — already covered by the `TestHarness` tests
in steps 1b/1c. Add a dump test:
```rust
#[tokio::test]
async fn dump_includes_notes() {
    let h = TestHarness::new();
    h.run(&["note", "global", "hello", "world"]).await.unwrap();

    let out = h.run(&["dump"]).await.unwrap();
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert!(v["notes"].as_array().unwrap().len() == 1);
}
```

### Step 2a: GitHub auth + notification polling

**New files:**
- `gissyphus/src/github.rs` — `get_token()` (runs `gh auth token`),
  `poll_notifications(base_url, token)` (calls GitHub API, returns
  parsed threads). Takes `base_url` for testability.
- `test-support/src/fake_github.rs` — `FakeGitHub::start()` spins
  up axum on `127.0.0.1:0`, serves fixture JSON.
- `test-support/fixtures/notifications.json` — captured/synthetic
  GitHub notifications response.

**Files changed:**
- `gissyphus/Cargo.toml` — add `reqwest` with `json` feature.
- `gissyphus/schema/` — add Toasty schema for `github_threads`.
- `gissyphus/src/db.rs` — regenerate with new model.

**Integration test** (`gissyphus/tests/sync.rs`):
```rust
#[tokio::test]
async fn parse_notifications_into_threads() {
    let gh = FakeGitHub::start().await;
    let threads = poll_notifications(&gh.base_url(), "fake-token").await.unwrap();
    assert!(!threads.is_empty());
    assert_eq!(threads[0].repo, "octocat/Hello-World");
    assert!(gh.was_called("GET /notifications"));
}
```

Note: `poll_notifications` is a pure function (URL + token → parsed
data), so calling it directly is fine here — no DB involved.

### Step 2b: Background sync task

**New files:**
- `gissyphus/src/sync.rs` — `run_sync(db, base_url, token)` async
  task. Polls notifications in a loop, upserts into `github_threads`,
  respects `X-Poll-Interval`.

**Files changed:**
- `gissyphus/src/main.rs` — spawn sync task on the tokio runtime
  alongside the ACP session (when running `acp proxy`).

**Integration test** (`gissyphus/tests/sync.rs`):
```rust
#[tokio::test]
async fn sync_upserts_threads() {
    let h = TestHarness::new();
    let gh = FakeGitHub::start().await;

    h.sync_once(&gh.base_url(), "fake-token").await.unwrap();

    let out = h.run(&["ls"]).await.unwrap();
    assert!(out.contains("Hello-World"));

    // Running again doesn't duplicate
    h.sync_once(&gh.base_url(), "fake-token").await.unwrap();
    let out2 = h.run(&["ls"]).await.unwrap();
    // same count
}
```

### Step 2c: query_activity tool

**Files changed:**
- `gissyphus/src/tools.rs` — add `query_activity` handler. Queries
  `github_threads` with optional scope prefix filter, joins with
  latest note summary per thread scope.
- `gissyphus/src/acp.rs` — register `query_activity` in the MCP
  server.

**Integration test** (`gissyphus/tests/e2e.rs`) — first use of
ScriptedAgent. This tests the full agent ↔ MCP pipeline, not the
tool logic (already covered by CLI tests):
```rust
#[tokio::test]
async fn scripted_agent_calls_query_activity() {
    let h = TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(&gh.base_url(), "fake-token").await.unwrap();

    let agent = ScriptedAgent::new()
        .on_prompt(r".*", |_, turn| {
            turn.call_tool("query_activity", json!({}))
                .then_text("Done.")
        });

    h.run_session_with(agent).await.unwrap();
}
```

This step also requires building out `ScriptedAgent` in
`test-support/src/scripted_agent.rs`.

### Step 3a: Thread detail fetching

**New files:**
- `test-support/fixtures/pr_comments.json` — sample PR comments
- `test-support/fixtures/issue_comments.json` — sample issue comments

**Files changed:**
- `gissyphus/src/github.rs` — add `fetch_issue_comments()`,
  `fetch_pr_comments()`, `fetch_pr_reviews()`. All take `base_url`.
- `gissyphus/schema/` — add Toasty schema for `events`.
- `gissyphus/src/db.rs` — regenerate.
- `test-support/src/fake_github.rs` — add routes for
  `/repos/:owner/:repo/issues/:number/comments` etc.

**Integration test** (`gissyphus/tests/sync.rs`):
```rust
#[tokio::test]
async fn fetch_pr_comments() {
    let gh = FakeGitHub::start().await;
    let comments = fetch_issue_comments(
        &gh.base_url(), "fake-token", "octocat", "Hello-World", 123
    ).await.unwrap();
    assert!(!comments.is_empty());
    assert!(comments[0].author.is_some());
}
```

### Step 3b: get_thread_detail + get_activity_log tools

**Files changed:**
- `gissyphus/src/tools.rs` — add `get_thread_detail` (fetches from
  GitHub if stale, stores in events, returns everything) and
  `get_activity_log` (queries activity_log table). Both
  `get_thread_detail` and `save_note` log entries to `activity_log`.
- `gissyphus/src/acp.rs` — register both tools.

**Integration test** (`gissyphus/tests/e2e.rs`) — full workflow
with scripted agent. Tests the agent ↔ MCP pipeline for a
multi-tool conversation:
```rust
#[tokio::test]
async fn whats_new_then_drill_in() {
    let h = TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(&gh.base_url(), "fake-token").await.unwrap();

    let agent = ScriptedAgent::new()
        .on_prompt(r"what.s new", |_, turn| {
            turn.call_tool("query_activity", json!({}))
                .then_text("Found threads. Let me check the top one.")
                .call_tool("get_thread_detail", json!({
                    "scope": "github:octocat/Hello-World#123"
                }))
                .then_text("Here are the details.")
                .call_tool("save_note", json!({
                    "scope": "github:octocat/Hello-World#123",
                    "summary": "Reviewed, looks good",
                    "details": "All comments addressed."
                }))
                .then_text("Note saved.")
        });

    h.run_session_with(agent).await.unwrap();

    // Verify via CLI path
    let out = h.run(&["notes", "github:octocat/Hello-World#123"]).await.unwrap();
    assert!(out.contains("Reviewed, looks good"));

    let out = h.run(&["log"]).await.unwrap();
    assert!(out.contains("viewed"));
    assert!(out.contains("noted"));
}
```

### Step 4: Prompt iteration

No code changes planned — this is the experimental phase. Run the
agent, see what works, tweak `SYSTEM_PROMPT` and tool outputs based
on real usage. Likely changes:
- Adjust what `query_activity` returns (too much? too little?)
- Refine note-writing instructions
- Discover missing tools or parameters

**Live test** (`gissyphus/tests/e2e_live.rs`, `#[ignore]`):
```rust
#[tokio::test]
#[ignore] // requires real agent, run with: cargo test -- --ignored
async fn live_agent_whats_new() {
    let h = TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(&gh.base_url(), "fake-token").await.unwrap();

    h.run_session_live("what's new?").await.unwrap();

    let out = h.run(&["log"]).await.unwrap();
    assert!(out.contains("queried"));
}
```

## Testing strategy

### Workspace layout

Convert to a Cargo workspace with a `test-support` crate:

```
Cargo.toml                     — workspace root
gissyphus/
  Cargo.toml                   — [[bin]] crate
  src/
    main.rs, config.rs, acp.rs, db.rs, tools.rs, github.rs, sync.rs
  tests/
    notes.rs                   — note CRUD, scope hierarchy
    sync.rs                    — GitHub sync against fake server
    e2e.rs                     — full pipeline with scripted agent
    e2e_live.rs                — real agent tests (#[ignore])
test-support/
  Cargo.toml                   — lib crate, dev-dependency
  src/
    lib.rs
    scripted_agent.rs
    fake_github.rs
    db.rs
    fixtures.rs                — include_str! embedded fixtures
  fixtures/
    notifications.json
    pr_comments.json
    issue_comments.json
```

### Dependency injection boundaries

- `github.rs` takes a `base_url: &str` — tests pass
  `http://localhost:PORT`, prod passes `https://api.github.com`
- `tools.rs` functions are called by both CLI subcommands and MCP
  handlers — same code path either way
- `gissyphus::run(&[...])` is the primary test entry point — exercises
  arg parsing → DB → tool logic → output formatting
- `--db <path>` flag lets tests point at a temp dir
- `run_session_with(agent, &db_path)` takes a `DynConnectTo<Client>`
  — tests pass a `ScriptedAgent`

### test-support crate

#### TestHarness

Owns a `TempDir` and provides a `run()` method that automatically
injects `--db <tempdir>/gissyphus.db` into every invocation:

```rust
pub struct TestHarness {
    dir: TempDir,
}

impl TestHarness {
    pub fn new() -> Self {
        Self { dir: TempDir::new().unwrap() }
    }

    fn db_path(&self) -> String {
        self.dir.path().join("gissyphus.db").display().to_string()
    }

    pub async fn run(&self, args: &[&str]) -> Result<String> {
        let db = self.db_path();
        let full_args: Vec<&str> =
            ["--db", &db].iter().copied().chain(args.iter().copied()).collect();
        gissyphus::run(&full_args).await
    }
}
```

Tests become:
```rust
#[tokio::test]
async fn note_roundtrip() {
    let h = TestHarness::new();
    h.run(&["note", "global", "hello", "world"]).await.unwrap();
    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("hello"));
}
```

#### ScriptedAgent

A fake ACP agent that matches prompts via regex and executes scripted
tool calls. Implements `ConnectTo<Client>` so it plugs directly into
`run_session`.

```rust
let agent = ScriptedAgent::new()
    .on_prompt(r"what.s new", |captures, turn| {
        // captures: Vec<String> from regex groups (empty if none)
        turn.call_tool("query_activity", json!({}))
            .then_text("Here's what's new...")
    })
    .on_prompt(r"show me (.+?)#(\d+)", |captures, turn| {
        // captures: ["rust-lang/rust", "12345"]
        turn.call_tool("get_thread_detail", json!({
            "repo": captures[0],
            "number": captures[1].parse::<u64>().unwrap()
        }))
        .then_text(format!("Details for {}#{}...", captures[0], captures[1]))
    })
    .unmatched_prompt(|text, turn| {
        // fallback — panic in strict mode, echo in loose mode
        turn.then_text(format!("unscripted: {text}"))
    });
```

The closure receives `captures: Vec<String>` (the regex capture
groups, empty vec if no groups) and a `TurnBuilder` for scripting
the response. The agent matches prompts in registration order,
first match wins.

Tool calls are real — the scripted agent sends them through the MCP
server, receives actual results from the tool handlers, and can
optionally assert on those results.

#### FakeGitHub

A local HTTP server (axum on `127.0.0.1:0`) that serves fixture
JSON files. Supports:
- `GET /notifications` — returns `fixtures/notifications.json`
- `GET /repos/:owner/:repo/issues/:number/comments` — returns
  fixture comments
- Configurable `X-Poll-Interval` and `Last-Modified` headers
- Request logging for assertions ("was this endpoint called?")

### Test tiers

- **CLI integration tests** (`tests/notes.rs`, `tests/sync.rs`):
  primary test suite. Use `gissyphus::run()` to exercise the full
  stack. Temp-dir databases, fake GitHub server. Run on every commit.
- **MCP wiring tests** (`tests/mcp.rs`): launch MCP server, use
  `rmcp` client to call tools, verify serialization round-trips.
  Not re-testing tool logic.
- **E2e agent tests** (`tests/e2e.rs`): scripted agent calls tools
  through MCP, verify the conversation pipeline works. Assertions
  on DB state via `gissyphus::run()` CLI path.
- **Live tests** (`tests/e2e_live.rs`, `#[ignore]`): real agent
  against fake GitHub. Run manually or nightly. Loose assertions.
