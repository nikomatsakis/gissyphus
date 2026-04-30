# Gissyphus

Gissyphus is a GitHub notification triage assistant powered by [ACP](https://agentclientprotocol.com/). It wraps an LLM agent and gives it tools to query your GitHub notifications, manage triage state, and maintain a curated attention queue.

You interact conversationally through any ACP-compatible front-end (kiro-cli, claude-code, etc.). The agent triages your notifications, shows you verbatim content when you drill in, tracks what you've read, and learns your preferences through notes.

## Operating modes

- **`acp agent`** — self-contained: spawns its own LLM agent, acts as a full ACP endpoint over stdio. This is the primary mode.
- **`acp proxy`** — sits between a client and an external conductor, injecting MCP tools and an initial prompt.
- **`mcp`** — standalone MCP server over stdio, for use with any MCP client.

All three modes expose the same tools. The difference is who manages the agent lifecycle.

## Key concepts

- **Scopes** — hierarchical strings like `global`, `github:rust-lang`, `github:rust-lang/rust`, `github:rust-lang/rust#123`. Used for notes, thread lookup, and queue items.
- **Queue** — the agent's curated attention list. Items arrive from notifications and saved searches (auto-managed) or are added manually by the agent. Dismissed items stay hidden until conditions change.
- **Notes** — persistent rules and context at any scope level. The agent reads these before triaging.
- **Triage state** — per-thread read waterline, follow-up flag, and summary. Updated as you work through threads.
