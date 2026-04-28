# Architecture

Gissyphus is an **ACP client** with a terminal UI.
It connects to an external AI agent (e.g., Claude Code) over the
[Agent Client Protocol (ACP)](https://agentclientprotocol.com/)
and gives that agent MCP tools to control what the user sees.
The agent drives the experience; Gissyphus renders it.

## High-level picture

```
┌──────────────────────────────────┐
│  ACP Agent (Claude Code, etc.)   │  External process, spawned
│  Receives prompts, calls tools,  │  over stdio
│  decides what to show            │
└──────────┬───────────────────────┘
           │ ACP (JSON-RPC / stdio)
┌──────────▼───────────────────────┐
│  Gissyphus                       │
│                                  │
│  ┌───────────────────────────┐   │
│  │ MCP Server (per-session)  │   │  Tools the agent can call:
│  │  show-screen              │   │  show-screen, fetch-notifications,
│  │  fetch-notifications      │   │  fetch-pr, save-note, get-notes,
│  │  fetch-pr / fetch-issue   │   │  save-prompt, etc.
│  │  save-note / get-notes    │   │
│  │  save-prompt              │   │
│  └───────────────────────────┘   │
│                                  │
│  ┌───────────────────────────┐   │
│  │ TUI Renderer              │   │  Renders markdown from
│  │  ratatui + tui-markdown   │   │  show-screen calls.
│  │  widget code blocks       │   │  Sends user actions back
│  │  action: links            │   │  as prompts.
│  │  chat input pane          │   │
│  └───────────────────────────┘   │
│                                  │
│  ┌───────────────────────────┐   │
│  │ Toasty DB (SQLite)        │   │  Agent's notes, editable
│  │                           │   │  prompts, cached data
│  └───────────────────────────┘   │
└──────────────────────────────────┘
```

## The core loop

1. Gissyphus spawns an ACP agent and opens a session.
2. It registers an MCP server on that session, exposing tools
   like `show-screen` and `fetch-notifications`.
3. It sends the **opening prompt**, which includes a `<system-prompt>`
   preamble (who you are, what tools are available, the user's saved
   prompts and global notes) followed by the user's opening instruction
   (e.g., "Review recent unread notifications").
4. The agent calls tools — fetches GitHub data, then calls `show-screen`
   with a markdown string describing what to display.
5. The TUI renders the markdown.
6. The user either selects an action or types in the chat box.
7. That interaction becomes the next prompt to the agent. Go to step 4.

The agent maintains a continuous ACP session, so it has full conversation
context across the entire interaction.

## Rendering: markdown with extensions

The agent's primary output is **markdown**. The TUI renders it using
`tui-markdown` / `pulldown-cmark`, with two extensions for interactivity:

### Action links

Standard markdown links with an `action:` URL scheme become selectable
items in the TUI:

```markdown
- [📝 View summary (3 new commits)](action:show-summary)
- [💬 Read comments (5 unread)](action:show-comments)
- [🔍 Search for something specific](action:search)
```

The TUI renders these as focusable items. Arrow keys move between them.
When the user presses Enter, the action is sent back to the agent as:

```
<action-url>show-summary</action-url>
```

Regular `https://` links open in the user's browser.

### Widget code blocks

Fenced code blocks with a `widget:*` info string contain YAML describing
structured content that the TUI knows how to render:

````markdown
```widget:notification-list
items:
  - repo: rust-lang/rust
    number: 12345
    kind: pr
    title: "Borrow checker refactor"
    priority: high
    unread_comments: 5
  - repo: tokio-rs/tokio
    number: 5678
    kind: issue
    title: "Breaking change in runtime"
    priority: high
    unread_comments: 2
```
````

Each widget type has a fixed rendering and built-in actions. Selecting an
item in a `notification-list` sends:

```
<widget-action type="notification-list" item="rust-lang/rust#12345" action="select" />
```

The agent receives this and decides what to do next (typically fetch
details and call `show-screen` again with a detail view).

### Why markdown?

- LLMs are already excellent at producing markdown.
- The `show-screen` tool is simple: just `show-screen(markdown="...", breadcrumbs=[...])`.
- The same output is readable outside the TUI (in a log file, a pager, a browser).
- The widget vocabulary can grow incrementally without changing the protocol.

## MCP tools

The MCP server registered on each session exposes these tools to the agent:

### `show-screen`

The primary rendering tool. The agent calls this to update what the user sees.

Parameters:
- `markdown` — the markdown content to render (with action links and widget blocks)
- `breadcrumbs` — the navigation trail, e.g. `["Welcome", "rust-lang", "rust", "PR #12345"]`

### `fetch-notifications`

Query the user's GitHub notifications. Uses `gh auth token` for
authentication and hits the GitHub API directly.

Parameters: filters (repo, reason, read/unread, etc.)

Returns: structured notification data the agent can embed in widgets or
describe in prose.

### `fetch-pr` / `fetch-issue` / `fetch-comments`

Drill into specific GitHub items. Returns structured data about a PR,
issue, or comment thread.

### `save-note` / `get-notes` / `delete-notes`

The agent's memory. Notes are freeform text, scoped to a hierarchy:

- `save-note(scope="global", content="Always show security issues first")`
- `save-note(scope="rust-lang/rust", content="Niko prefers compiler PRs grouped by area: borrowck, typeck, mir")`
- `save-note(scope="rust-lang/rust#12345", content="Reviewed first 3 commits, waiting on benchmark results")`

`get-notes(scope="rust-lang/rust")` returns notes matching that scope
**and all parent scopes** (global, rust-lang), so the agent always has
full context for where the user is navigating.

`delete-notes(scope="rust-lang/rust")` lets the user say "forget what
you know about my preferences for this repo."

### `save-prompt`

Edit the named prompt fragments that get injected into every session's
system context:

- `save-prompt(key="opening", value="Review unread notifications, group async ecosystem items together")`

See [How learning works](#how-learning-works) below.

## How learning works

There is no hidden tracking or heuristic scoring. "Learning" is the agent
writing notes to itself that it reads back later.

The agent has two persistence mechanisms:

### Editable prompts

A small set of named prompt fragments stored in Toasty. These are
injected into the system context at the start of every session:

| Key | Default | Purpose |
|-----|---------|---------|
| `opening` | "Review recent unread notifications" | What to do on launch |
| `global_preferences` | *(empty)* | General display/behavior preferences |

The agent can edit these via `save-prompt`. For example, after noticing
the user always asks for async items grouped together, the agent might
say: "I notice you always ask for async ecosystem items grouped together.
Want me to update your opening prompt to do that automatically?" If the
user agrees, the agent calls `save-prompt`.

### Scoped notes

Freeform text entries stored in Toasty with a hierarchical scope:

```
scope          │ example content
───────────────┼──────────────────────────────────────────────
global         │ "Always show security issues first"
rust-lang      │ "Core team member, show governance discussions"
rust-lang/rust │ "Group compiler PRs by area: borrowck, typeck, mir"
rust-lang/rust#12345 │ "Reviewed commits 1-3, waiting on benchmarks"
```

When the agent navigates to a specific context, it calls `get-notes`
to load relevant notes. It decides what's worth remembering and writes
new notes based on the conversation.

### Why this design?

- **No magic** — learning is literally text the agent wrote down.
- **Inspectable** — "What do you know about my preferences for X?"
  → the agent reads back its notes.
- **Editable** — "Forget my preferences for X" → delete notes for
  that scope.
- **Survives sessions** — notes live in Toasty, loaded via MCP tools
  into each new session.
- **The agent decides what matters** — no click tracking or behavioral
  heuristics. The agent makes judgment calls about what to remember.

## Widget types

The initial widget vocabulary:

| Widget | Description | Built-in actions |
|--------|-------------|-----------------|
| `notification-list` | List of notifications with priority/unread badges | Select → navigate to item |
| `issue` | Detail card for an issue (title, status, labels, participants) | — |
| `pr` | Detail card for a PR (title, status, CI, reviewers) | — |
| `comment-thread` | Sequence of comments with author/timestamp | — |
| `action-menu` | Simple list of labeled choices | Select → trigger action |

Each widget type defines its own YAML schema. The TUI handles rendering
and interaction; the agent just provides the data.

## User interaction → agent messages

There are three kinds of messages the TUI sends back to the agent:

1. **Chat text** — the user typed something in the chat box:
   ```
   Show me security-related notifications
   ```

2. **Action link** — the user selected a markdown link:
   ```
   <action-url>search</action-url>
   ```

3. **Widget action** — the user interacted with a widget:
   ```
   <widget-action type="notification-list" item="rust-lang/rust#12345" action="select" />
   ```

All three are sent as ACP prompts. The agent has full conversation context
and knows how to respond.

## Data layer: Toasty

Persistent state is stored using [Toasty](https://github.com/tokio-rs/toasty),
an async ORM that supports SQLite locally and can migrate to PostgreSQL or
DynamoDB later.

Models include:

- **Note** — the agent's scoped memory
  - `scope` (string, indexed) — "global", "rust-lang", "rust-lang/rust", "rust-lang/rust#12345"
  - `content` (string)
  - `created_at` / `updated_at`
- **Prompt** — named, editable prompt fragments
  - `key` (string, unique) — "opening", "global_preferences"
  - `value` (string)
- **Notification** — cached GitHub notification data

## Configuration

Gissyphus is configured via a TOML file (e.g., `~/.config/gissyphus/config.toml`):

```toml
# Which ACP agent to launch (from the ACP registry)
agent = "claude-code"

# Initial prompt values (the agent can edit these over time)
[prompts]
opening = "Review recent unread notifications"
```

The agent is launched using the [`acpr`](https://crates.io/crates/acpr)
crate, which resolves agent names from the
[ACP registry](https://agentclientprotocol.com/get-started/registry)
and handles downloading/caching/spawning. `Acpr` implements
`ConnectTo<Client>`, so it plugs directly into the ACP client builder:

```rust
let agent = Acpr::new(&config.agent);

Client.builder()
    .name("gissyphus")
    .connect_with(agent, async |cx| {
        // ...
    })
    .await?;
```

## Key crates

| Crate | Role |
|-------|------|
| `agent-client-protocol` | ACP client SDK — connects to the agent, manages sessions |
| `acpr` | Launches ACP agents from the registry, implements `ConnectTo<Client>` |
| `ratatui` + `crossterm` | Terminal UI framework |
| `tui-markdown` | Renders markdown to ratatui `Text` |
| `pulldown-cmark` | Markdown parsing (used by tui-markdown, also for widget/link extraction) |
| `toasty` (+ `toasty-driver-sqlite`) | Async ORM for local persistence |
| `octocrab` or `reqwest` | GitHub API access |
| `serde` + `serde_yaml` | Widget YAML parsing |
| `clap` | CLI argument parsing |

## Threading model

ratatui is synchronous and wants the main thread. The ACP session is
async and runs on tokio. They communicate via `tokio::sync::mpsc`
channels:

- **Main thread**: ratatui event loop. Polls crossterm events and
  channel receivers on each tick (~50ms).
- **Tokio runtime** (background thread): runs the ACP client, session,
  and MCP tool handlers.

Channels:
- `screen_tx → screen_rx`: MCP `show_screen` handler sends screen
  updates to the TUI.
- `prompt_tx → prompt_rx`: TUI sends user input (chat text, action
  selections) to the ACP session task, which calls `session.send_prompt()`.
- `chat_tx → chat_rx`: ACP session task forwards agent text chunks
  to the TUI's chat pane.
