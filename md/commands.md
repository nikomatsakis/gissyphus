# Commands Reference

## Sync & overview

| Command | Description |
|---------|-------------|
| `sync` | Poll notifications + run saved searches |
| `ls [scope] [flags]` | List threads in sections |
| `queue [--reason R]` | Show curated attention list |
| `dump` | Full database as JSON |
| `log [--since T] [--limit N]` | Activity log |

### `ls` flags

| Flag | Effect |
|------|--------|
| `--since TIME` | Only threads updated after TIME (RFC 3339) |
| `--unread` | Only threads with unread events |
| `--follow-up` | Only threads marked for follow-up |
| `--status S` | Filter by subject status (open, closed, merged) |
| `--label L` | Filter by label name |
| `--reason R` | Filter by notification reason |
| `--notifications` | Show only the Notifications section |
| `--section NAME` | Show only a specific queue section |

Flags combine with AND. Scope argument is positional and filters by prefix.

## Thread detail

| Command | Description |
|---------|-------------|
| `show <scope>` | Thread detail with events and comment URLs |
| `show-content <url>` | Fetch verbatim GitHub content (CLI) |
| `clear-cache <scope>` | Force re-fetch of cached events |

In ACP mode, `present-content` streams content directly to the user via `session/update` notifications. The agent receives only a confirmation.

## Triage state

| Command | Description |
|---------|-------------|
| `mark-read <scope>` | Set read_up_to to latest event ID |
| `set-follow-up <scope>` | Flag thread for user action |
| `clear-follow-up <scope>` | Clear the flag |
| `set-summary <scope> <text>` | One-liner triage status |
| `snooze <scope> <time>` | Hide until time (RFC 3339) |
| `unsnooze <scope>` | Remove snooze |

## Notes

| Command | Description |
|---------|-------------|
| `note <scope> <summary> [details]` | Save/update a note |
| `notes [scope] [--with-parents]` | List notes |
| `delete-note <scope>` | Delete a note |

## Queue management

| Command | Description |
|---------|-------------|
| `queue-add <scope> <reason>` | Manually add (agent-managed) |
| `queue-dismiss <scope>` | Hide (prevents auto re-add) |
| `queue-remove <scope>` | Hard delete |
| `queue-search-add <name> <query>` | Add a saved search |
| `queue-search-list` | List saved searches |
| `queue-search-remove <name>` | Remove a saved search |

## ACP / MCP modes

| Command | Description |
|---------|-------------|
| `acp agent [--trace PATH] [--serve]` | Self-contained ACP endpoint |
| `acp proxy` | ACP proxy mode |
| `mcp` | Standalone MCP server |

## Scopes

Hierarchical strings: `global`, `github:org`, `github:org/repo`, `github:org/repo#N`.

Designed to be source-agnostic — future sources (e.g. Zulip) would use `zulip:stream/topic`.

## Notification reasons

`assign`, `author`, `comment`, `ci_activity`, `invitation`, `manual`, `mention`, `review_requested`, `security_alert`, `state_change`, `subscribed`, `team_mention`.
