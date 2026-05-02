# Web UI

## Overview

`gissyphus serve` starts an axum web server that serves a browser-based chat UI. The browser runs a full ACP client that talks to an in-process conductor over WebSocket. The conductor wires the gissyphus proxy and an LLM agent together — identical to `acp agent` mode, but with a browser frontend instead of stdio.

```
Browser (ACP Client)
  ├─ mynah-ui (chat rendering)
  └─ ACP TypeScript SDK (ClientSideConnection)
        │
        │ WebSocket (JSON-RPC, one message per frame)
        ▼
Axum server
  ├─ /ws endpoint (bridges WS ↔ in-memory pipe)
  ├─ static file serving (rust-embed)
  └─ ConductorImpl (in-process)
        ├─ GissyphusProxy (MCP tools, initial prompt)
        └─ LLM Agent (spawned via --cmd or config)
```

## Frontend stack

- **mynah-ui** (`@aws/mynah-ui`) — chat UI library, renders markdown, code blocks, syntax highlighting, buttons, forms. Not React — it manages its own DOM.
- **ACP TypeScript SDK** (`@agentclientprotocol/sdk`) — `ClientSideConnection` implements the ACP client protocol. Connected via a `webSocketStream` adapter that creates an ACP `Stream` from a browser `WebSocket`.
- **Vite** — bundles TypeScript to static assets. Output goes to `web/dist/`, embedded into the Rust binary via `rust-embed`.

### Key frontend files

```
web/
  src/
    main.ts       — creates MynahUI + ACP connection, wires events
    ws-stream.ts  — WebSocket-to-ACP Stream adapter
  index.html      — container div + VS Code CSS variable overrides
  vite.config.ts  — Vite config with @rollup/plugin-commonjs for mynah-ui UMD
```

### ACP ↔ mynah-ui wiring

| ACP event | mynah-ui action |
|---|---|
| `agent_message_chunk` | Accumulate text, `updateLastChatAnswer()` |
| `tool_call` | `addChatItem()` with tool info |
| `requestPermission` | `addChatItem()` with approve/deny buttons |
| User types prompt | `connection.prompt()` |
| User clicks permission button | Resolve pending `requestPermission` promise |

Streaming text is accumulated in a `streamingBody` variable and sent as the full body on each chunk (mynah-ui replaces, not appends).

## Backend: serve mode

`serve.rs` handles the `/ws` WebSocket endpoint. On each connection:

1. Builds the agent connector from config (registry or command)
2. Opens a fresh `Gissyphus` instance (DB + GitHub URL)
3. Creates `GissyphusProxy` with the gissyphus instance
4. Builds `ConductorImpl` with the proxy and agent
5. Creates a `tokio::io::duplex` pair as an in-memory pipe
6. Spawns two bridge tasks:
   - **WS → conductor**: reads WS text frames, writes ndjson lines into the pipe
   - **Conductor → WS**: reads ndjson lines from the pipe, sends as WS text frames
7. Runs the conductor on the pipe

The conductor sees the pipe as a normal ACP byte stream (same as stdio). The bridge tasks translate between WebSocket frames and ndjson lines.

Static files are served via `rust-embed` with SPA fallback (any path without a file extension returns `index.html`).

## CSS theming

mynah-ui uses `--vscode-*` CSS custom properties for theming. Outside VS Code, these must be set explicitly. `index.html` defines a dark theme by setting all required variables on `:root`.

## Permission handling

Permission requests from the agent flow through to the browser client. The UI shows approve/deny buttons using mynah-ui's button cards. The proxy should auto-approve its own MCP tools (TODO — not yet implemented).

## Build workflow

```bash
# Frontend
cd web && npm run build    # tsc + vite → web/dist/

# Backend (embeds web/dist/ via rust-embed)
cargo build

# Run
cargo run -- --cmd 'kiro-cli acp' serve
# or with config file: cargo run -- serve
```

The frontend must be built before `cargo build` — rust-embed reads from `web/dist/` at compile time.
