# AGENTS.md

Gissyphus is a GitHub notification assistant with an ACP-based web UI. This file gives high-level pointers into the codebase.

## Project structure

```
gissyphus/          — Rust crate (library + binary)
  src/lib.rs        — Gissyphus struct, run() entry point, dispatch()
  src/config.rs     — CLI args (clap), AgentConfig, ToolCommand enum
  src/acp.rs        — GissyphusProxy: ACP proxy with MCP tools + initial prompt
  src/mcp.rs        — MCP server builder (gissyphus tool + present-content tool)
  src/serve.rs      — axum web server, WebSocket-to-conductor bridge
  src/tools.rs      — all tool implementations (query_activity, notes, queue, etc.)
  src/sync.rs       — GitHub notification sync
  src/github.rs     — GitHub API (gh CLI or reqwest)
  src/db/           — SQLite via Toasty ORM, versioned schemas
  tests/            — integration tests using TestHarness + FakeGitHub
web/                — Browser frontend (TypeScript, no React)
  src/main.ts       — mynah-ui chat + ACP ClientSideConnection wiring
  src/ws-stream.ts  — WebSocket-to-ACP Stream adapter
  index.html        — HTML shell with dark theme CSS variables
md/                 — mdbook documentation source
test-support/       — TestHarness, FakeGitHub fixture server
```

## Key architectural decisions

- **ACP over WebSocket**: The browser runs a real ACP client (TypeScript SDK). The Rust server bridges WebSocket frames to an in-process conductor via `tokio::io::duplex`. No custom protocol — standard ACP JSON-RPC.
- **mynah-ui**: Chat UI library from `@aws/mynah-ui`. UMD bundle, not React. Handles markdown, code blocks, syntax highlighting, streaming, buttons, forms.
- **In-process conductor**: `gissyphus serve` doesn't spawn a subprocess for the conductor. It instantiates `ConductorImpl` in-process with `GissyphusProxy` as a proxy and the configured LLM agent as the successor.
- **Proxy auto-approval**: The proxy should auto-approve permission requests for its own MCP tools (gissyphus tools). Other tool permissions (file writes, shell, etc.) pass through to the browser for user approval. (TODO: not yet implemented)
- **Single dispatch path**: All tool commands go through `Gissyphus::dispatch()` — CLI, MCP, and web UI all use the same code path.

## How to build and run

```bash
# Build frontend (must happen before cargo build)
cd web && npm install && npm run build

# Build Rust (embeds web/dist/ via rust-embed)
cargo build

# Run web UI
cargo run -- --cmd 'kiro-cli acp' serve

# Run tests
cargo test --all --workspace
```

## Logs

Runtime logs are written to `~/Library/Caches/gissyphus/gissyphus.log`.

## Current TODOs

- Proxy should auto-approve its own MCP tool permissions
- `present-content` tool output should go to a separate UI pane (right column) via custom ACP notification
- Dark theme CSS variables need refinement
