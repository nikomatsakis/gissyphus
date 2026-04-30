# Schema Versioning

## Current state

- **Version 7** — the current schema, with no table name prefix
- Models defined in `db/v7.rs`
- `schema_version` table (one row, one integer) tracks the version
- On open: fresh → create + seed defaults, current → no-op, old < 7 → nuke and recreate

## Table name prefixes

Toasty supports `Db::builder().table_name_prefix("v8_")`, which makes `Note` → `v8_notes`, `Event` → `v8_events`, etc. This lets old and new schema versions coexist in the same database file.

v7 uses no prefix (legacy). Future versions use `v8_`, `v9_`, etc.

## How to add v8

1. **Copy `v7.rs`** — it's frozen, never edited again
2. **Create `v8.rs`** with the new Toasty models
3. **In `db/mod.rs`**:
   - Change `pub use v8::*`
   - Set `TABLE_PREFIX = "v8_"`
   - Set `SCHEMA_VERSION = 8`
   - Update `build_db` to use v8 models
4. **Add migration** in the `Migrate` arm of `open()`:
   ```rust
   if from_version == 7 {
       // Create v8_ tables
       let new_db = build_db(path, "v8_").await?;
       new_db.push_schema().await?;
       // Read from unprefixed tables (v7)
       let mut old_db = build_db(path, "").await?; // v7 models still work
       let mut new_db = build_db(path, "v8_").await?;
       migrate_v7_to_v8(&mut old_db, &mut new_db).await?;
       // Drop unprefixed tables
       drop_tables_with_prefix(path, "")?;
       set_version(path)?;
   }
   ```
5. **Write `migrate_v7_to_v8`** — reads v7 types, writes v8 types. Type-safe Toasty code, no raw SQL.

## Why this approach

- **One DB file** — no backup files cluttering the filesystem
- **Coexistence** — old and new tables live side by side during migration
- **Type-safe** — migration uses Toasty models, not raw SQL strings
- **Cloud-ready** — same approach works for cloud-hosted SQL (just different table prefixes in the same database)
- **Rollback** — if v8 has a bug, the v7 tables are still there (until explicitly dropped)

## What gets preserved

Notes, thread_state, saved_searches, and queue items are the most important — they contain user-created data. github_threads, events, subjects, and activity_log are re-fetchable but migrated to avoid a full re-sync.
