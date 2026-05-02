# Architecture

## Codebase layout

```
gissyphus/src/
  lib.rs        — Gissyphus struct, run(), dispatch(), stdio helpers
  main.rs       — logging setup, runtime
  config.rs     — Cli, Command, AcpMode, ToolCommand, AgentConfig
  db/mod.rs     — open(), migrate(), version check, pub use v7::*
  db/v7.rs      — current Toasty models (frozen when v8 is created)
  tools.rs      — tool functions (query_activity, get_thread_detail, etc.)
  github.rs     — gh api wrapper + reqwest fallback for tests
  sync.rs       — sync_once (notifications + queue searches)
  acp.rs        — GissyphusProxy (ConnectTo<Conductor>), PendingInit
  mcp.rs        — MCP server: gissyphus tool + present-content tool
  serve.rs      — axum web server, WebSocket-to-conductor bridge
web/
  src/main.ts      — mynah-ui + ACP client wiring
  src/ws-stream.ts — WebSocket-to-ACP Stream adapter
  index.html       — HTML shell + dark theme CSS variables
  vite.config.ts   — Vite bundler config
test-support/
  src/lib.rs         — TestHarness
  src/fake_github.rs — axum fixture server
  fixtures/          — notifications.json, issue_comments.json, issue.json, pull_request.json
```

## The Gissyphus struct

Central state. Owns `Db` + `github_base_url`. All modules are private except `config` — the public API is `Gissyphus::open()`, `dispatch()`, `sync_once()`, `build_mcp_server()`, and `run()`.

`dispatch()` handles all `ToolCommand` variants. Both the CLI `run()` path and the MCP tool handler go through `dispatch()`.

## Execution modes

### Agent mode (primary)

```
Client → Gissyphus [ConductorImpl: GissyphusProxy → LLM agent]
```

Gissyphus creates a conductor, wires in `GissyphusProxy` as a proxy, and connects to an LLM agent (via acpr or a command). The client talks ACP over stdio.

### Proxy mode

```
Client → Conductor → GissyphusProxy → Agent
```

`GissyphusProxy` implements `ConnectTo<Conductor>`. An external conductor manages the agent; gissyphus injects MCP tools and an initial prompt.

### Standalone MCP

```
MCP Client → Gissyphus MCP server
```

Just the MCP server over stdio. No ACP session management.

### Serve mode (web UI)

```
Browser → WebSocket → Axum → [ConductorImpl: GissyphusProxy → LLM agent]
```

Same as agent mode but the client is a browser. Axum bridges WebSocket frames to an in-memory pipe that the conductor reads/writes as ndjson. The browser runs the ACP TypeScript SDK as a `ClientSideConnection` with mynah-ui for rendering. See [Web UI](./web-ui.md) for details.

## MCP tools

Two tools registered on the MCP server:

**`gissyphus`** — accepts CLI-style args (`["ls", "--unread"]`), parses with clap, dispatches through `Gissyphus::dispatch()`. Parse errors return help text (not a crash).

**`present-content`** — fetches GitHub content by URL and either:
- Streams it to the user via an `mpsc` channel → `session/update` notifications (ACP mode)
- Returns it directly in the tool result (standalone MCP / CLI)

The CLI command is `show-content` (same functionality, no streaming). The MCP tool is named `present-content` to signal to the agent that the content goes directly to the human — the agent won't see it in the tool result, only a confirmation.

The channel is created per-session in `acp.rs` and passed to the MCP server builder.

## ACP proxy: PendingInit

When a session starts, the proxy:
1. Syncs notifications (`sync_once`)
2. Sends an initial prompt ("Review recent unread notifications")
3. Holds any user prompts until the initial prompt completes

`PendingInit` tracks which sessions have a pending initial prompt using a `HashSet<SessionId>` + `Notify`. User prompts `await` completion before being forwarded to the agent.

## GitHub API strategy

- **Real GitHub**: shell out to `gh api <endpoint>` (inherits auth from gh CLI)
- **Tests**: `reqwest` against `FakeGitHub` (local axum server, no auth)

Dispatch is based on `base_url == "https://api.github.com"`. The `Gissyphus` struct stores the base URL; tests pass the FakeGitHub URL.
