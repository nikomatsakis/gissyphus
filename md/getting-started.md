# Getting Started

## Prerequisites

- Rust toolchain (1.95+)
- `gh` CLI, authenticated (`gh auth login`)
- An ACP-compatible agent (e.g. claude-code via `acpr`)

## Build

```sh
cargo build --workspace
```

## Configuration

Config file at `~/.config/gissyphus/config.toml`:

```toml
# Use an agent from the ACP registry
agent = "claude-code"

# Or specify a command to spawn
# command = "kiro-cli acp"
```

CLI flags `--agent` and `--cmd` override the config file.

## First run

```sh
# Sync notifications and queue from GitHub
gissyphus sync

# See what's there
gissyphus ls
```

The database lives at `~/.local/share/gissyphus/gissyphus.db`.

## ACP mode

```sh
# Self-contained: spawns agent, acts as ACP endpoint
gissyphus acp agent

# With trace viewer for debugging
gissyphus acp agent --serve

# As a proxy (external conductor manages the agent)
gissyphus acp proxy
```

When a session starts, gissyphus automatically syncs notifications and sends an initial prompt to the agent asking it to review unread activity. See [Daily Workflow](./daily-workflow.md) for what this looks like in practice.

## Standalone MCP

```sh
gissyphus mcp
```

Exposes the `gissyphus` and `present-content` tools over stdio.
