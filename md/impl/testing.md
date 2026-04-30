# Testing

50 integration tests. Run with `cargo test --workspace`.

## TestHarness

`test_support::TestHarness` owns a `TempDir` and provides helpers:

- `run(&["ls", "--unread"])` — injects `--db <tempdir>/gissyphus.db`, calls `gissyphus::run()`
- `open_gissyphus(base_url)` — opens a `Gissyphus` instance pointed at a fake GitHub server
- `sync_once(base_url)` — runs one sync cycle
- `get_thread_detail(scope, base_url)` — dispatches `show` with a custom base URL
- `show_content(url, base_url)` — dispatches `show-content` with a custom base URL

Each test gets an isolated temp database.

## FakeGitHub

`test_support::fake_github::FakeGitHub` — an axum HTTP server on `127.0.0.1:0` that serves fixture JSON files. Tracks calls for assertions (`gh.was_called("GET /notifications")`).

Endpoints:
- `GET /notifications` — `fixtures/notifications.json` (2 threads: Issue + PR)
- `GET /repos/:o/:r/issues/:n/comments` — `fixtures/issue_comments.json`
- `GET /repos/:o/:r/issues/:n` — `fixtures/issue.json`
- `GET /repos/:o/:r/pulls/:n` — `fixtures/pull_request.json`
- `GET /repos/:o/:r/pulls/:n/comments` — inline review comment JSON
- `GET /repos/:o/:r/pulls/:n/reviews` — inline review JSON
- `GET /repos/:o/:r/issues/comments/:id` — single comment
- `GET /repos/:o/:r/pulls/comments/:id` — single review comment
- `GET /repos/:o/:r/pulls/:n/reviews/:id` — single review
- `GET /search/issues` — search results (1 item)

## GitHub API dispatch

The `github.rs` module dispatches based on `base_url`:
- `base_url == "https://api.github.com"` → `gh api <endpoint>` (shell out)
- Otherwise → `reqwest::get(base_url + endpoint)` (for tests)

This means tests never touch real GitHub. The `Gissyphus` struct stores the base URL; `TestHarness::open_gissyphus(base_url)` passes the FakeGitHub URL.

## Test coverage

- **Schema versioning** — fresh DB, current version no-op, old version recreated, missing version table
- **Notes** — CRUD, per-scope isolation, upsert, with-parents ancestor lookup
- **Sync** — upsert threads, no duplicates, subject auto-fetch
- **Triage** — mark-read waterline, follow-up toggle, set-summary, unread count, snooze hides from ls
- **Filters** — --unread, --follow-up, --status, --reason, --label, combined AND
- **Queue** — sync populates, no duplicates on resync, filter by reason, add/dismiss/remove, dismiss prevents re-add, notifications appear
- **Show-content** — comment URL, issue body URL, review comment URL, review URL, invalid URL error
- **Saved searches** — add, list, remove, defaults seeded
- **ls sections** — section flags, queue items in ls
