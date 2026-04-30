# WIP — Future plans

## Zulip integration

Expand beyond GitHub to track Zulip streams/topics. The queue
and triage layer (my_queue, thread_state, notes, saved_searches)
is already source-agnostic — scopes are just strings. Would need:

- `zulip.rs` — API client for polling messages
- `zulip_threads` table — mirrors Zulip topic state
- Zulip sync path in `sync_once`
- Scope convention: `zulip:stream/topic`

## Cloud-hosted SQL

Move from local SQLite to a cloud database. The prefix-based
migration framework (`table_name_prefix`) already supports this —
old and new schema versions coexist in the same database via
table prefixes (e.g. `v7_notes`, `v8_notes`).
