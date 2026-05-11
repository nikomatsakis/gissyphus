use test_support::fake_github::FakeGitHub;

#[tokio::test]
async fn sync_upserts_threads() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["ls"]).await.unwrap();
    assert!(
        out.contains("Hello-World"),
        "expected Hello-World in: {out}"
    );
    assert!(
        out.contains("Spoon-Knife"),
        "expected Spoon-Knife in: {out}"
    );

    // Running again doesn't duplicate
    h.sync_once(gh.base_url()).await.unwrap();
    let out2 = h.run(&["ls"]).await.unwrap();
    let count1 = out.lines().filter(|l| !l.is_empty()).count();
    let count2 = out2.lines().filter(|l| !l.is_empty()).count();
    assert_eq!(count1, count2, "sync should not duplicate threads");
}

#[tokio::test]
async fn ls_filters_by_scope() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["ls", "github:octocat/Hello-World"]).await.unwrap();
    assert!(
        out.contains("Hello-World"),
        "expected Hello-World in: {out}"
    );
    assert!(
        !out.contains("Spoon-Knife"),
        "should not contain Spoon-Knife in: {out}"
    );

    let out = h.run(&["ls", "github:octocat"]).await.unwrap();
    assert!(out.contains("Hello-World"));
    assert!(out.contains("Spoon-Knife"));

    let out = h
        .run(&["ls", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(out.contains("Greetings"));
    assert!(!out.contains("Add feature"));
}

#[tokio::test]
async fn ls_shows_note_summary() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    h.run(&[
        "note",
        "github:octocat/Hello-World#123",
        "Waiting on review",
        "",
    ])
    .await
    .unwrap();

    let out = h.run(&["ls"]).await.unwrap();
    assert!(
        out.contains("Waiting on review"),
        "expected note summary in: {out}"
    );
}

#[tokio::test]
async fn scope_delimiter_matching() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["ls", "github:octocat/Hello"]).await.unwrap();
    assert!(
        out.contains("No threads"),
        "partial match should not work: {out}"
    );
}

#[tokio::test]
async fn get_thread_detail_fetches_and_caches() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h
        .get_thread_detail("github:octocat/Hello-World#123", gh.base_url())
        .await
        .unwrap();

    assert!(out.contains("Greetings"), "expected title in: {out}");
    assert!(out.contains("octocat"), "expected author in: {out}");

    // Verify "viewed" was logged
    let log_out = h.run(&["log"]).await.unwrap();
    assert!(
        log_out.contains("viewed"),
        "expected 'viewed' in log: {log_out}"
    );
}

#[tokio::test]
async fn show_command_displays_cached_thread() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // First fetch detail to populate events
    h.get_thread_detail("github:octocat/Hello-World#123", gh.base_url())
        .await
        .unwrap();

    // Now show via CLI (no GitHub fetch since run() uses default base URL)
    // But the events are already cached from the get_thread_detail above
    let out = h
        .run(&["show", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(out.contains("Greetings"), "expected title in: {out}");
}

#[tokio::test]
async fn log_command_shows_activity() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    h.run(&["note", "github:octocat/Hello-World#123", "Looks good", ""])
        .await
        .unwrap();

    h.get_thread_detail("github:octocat/Hello-World#123", gh.base_url())
        .await
        .unwrap();

    let out = h.run(&["log"]).await.unwrap();
    assert!(out.contains("noted"), "expected 'noted' in: {out}");
    assert!(out.contains("viewed"), "expected 'viewed' in: {out}");
}

#[tokio::test]
async fn sync_populates_subjects() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // ls should show status for both threads
    let out = h.run(&["ls"]).await.unwrap();
    assert!(out.contains("(open)"), "expected status in: {out}");

    // Verify the PR endpoint was called
    assert!(
        gh.was_called("GET /repos/:owner/:repo/pulls/:number"),
        "should have fetched PR metadata"
    );
    // Verify the issue endpoint was called
    assert!(
        gh.was_called("GET /repos/:owner/:repo/issues/:number"),
        "should have fetched issue metadata"
    );
}

#[tokio::test]
async fn show_fetches_subject_if_missing() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h
        .get_thread_detail("github:octocat/Hello-World#123", gh.base_url())
        .await
        .unwrap();
    assert!(out.contains("Status: open"), "expected status in show: {out}");
}

#[tokio::test]
async fn mark_read_sets_waterline() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Fetch events first
    h.get_thread_detail("github:octocat/Hello-World#123", gh.base_url())
        .await
        .unwrap();

    // Before mark-read, ls should show unread events
    let out = h.run(&["ls"]).await.unwrap();
    assert!(out.contains("●"), "should show unread marker: {out}");

    // Mark read
    let out = h
        .run(&["mark-read", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(out.contains("Marked read"), "expected confirmation: {out}");

    // After mark-read, that thread should show no unread
    let out = h
        .run(&["ls", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(
        !out.contains("●"),
        "should not show unread after mark-read: {out}"
    );
}

#[tokio::test]
async fn follow_up_toggle() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Set follow-up
    let out = h
        .run(&["set-follow-up", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(out.contains("set"), "expected set: {out}");

    let out = h
        .run(&["ls", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(out.contains("⚑"), "should show follow-up marker: {out}");

    // Clear follow-up
    h.run(&["clear-follow-up", "github:octocat/Hello-World#123"])
        .await
        .unwrap();

    let out = h
        .run(&["ls", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(
        !out.contains("⚑"),
        "should not show follow-up after clear: {out}"
    );
}

#[tokio::test]
async fn set_summary_stores_text() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    h.run(&[
        "set-summary",
        "github:octocat/Hello-World#123",
        "waiting on review",
    ])
    .await
    .unwrap();

    let out = h
        .run(&["ls", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(
        out.contains("waiting on review"),
        "expected summary in ls: {out}"
    );
}

#[tokio::test]
async fn thread_with_no_state_shows_all_unread() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Fetch events to populate them
    h.get_thread_detail("github:octocat/Hello-World#123", gh.base_url())
        .await
        .unwrap();

    // Without any mark-read, all events should be unread
    let out = h
        .run(&["ls", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(out.contains("●2"), "should show 2 unread events: {out}");
}

#[tokio::test]
async fn show_content_fetches_comment_by_url() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    let out = h
        .show_content(
            "https://github.com/octocat/Hello-World/issues/123#issuecomment-456",
            gh.base_url(),
        )
        .await
        .unwrap();
    assert!(
        out.contains("great issue"),
        "expected comment body in: {out}"
    );
    assert!(out.contains("@octocat"), "expected author in: {out}");
}

#[tokio::test]
async fn show_content_fetches_issue_body() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    let out = h
        .show_content(
            "https://github.com/octocat/Hello-World/issues/123",
            gh.base_url(),
        )
        .await
        .unwrap();
    assert!(out.contains("issue body"), "expected issue body in: {out}");
}

#[tokio::test]
async fn show_content_invalid_url_returns_error() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    let result = h
        .show_content("https://example.com/not-github", gh.base_url())
        .await;
    assert!(result.is_err(), "should error on non-GitHub URL");
}

#[tokio::test]
async fn ls_unread_filter() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Fetch events for one thread
    h.get_thread_detail("github:octocat/Hello-World#123", gh.base_url())
        .await
        .unwrap();

    // Mark it read
    h.run(&["mark-read", "github:octocat/Hello-World#123"])
        .await
        .unwrap();

    // --unread should exclude the read thread
    let out = h.run(&["ls", "--unread"]).await.unwrap();
    assert!(
        !out.contains("Hello-World"),
        "read thread should be excluded: {out}"
    );
}

#[tokio::test]
async fn ls_follow_up_filter() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // No follow-ups set
    let out = h.run(&["ls", "--follow-up"]).await.unwrap();
    assert!(
        out.contains("No threads"),
        "no follow-ups should mean no results: {out}"
    );

    // Set follow-up on one thread
    h.run(&["set-follow-up", "github:octocat/Hello-World#123"])
        .await
        .unwrap();

    let out = h.run(&["ls", "--follow-up"]).await.unwrap();
    assert!(
        out.contains("Hello-World"),
        "follow-up thread should appear: {out}"
    );
    assert!(
        !out.contains("Spoon-Knife"),
        "non-follow-up thread should be excluded: {out}"
    );
}

#[tokio::test]
async fn ls_status_filter() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Both fixtures are "open"
    let out = h.run(&["ls", "--status", "open"]).await.unwrap();
    assert!(
        out.contains("Hello-World"),
        "open issue should match: {out}"
    );

    let out = h.run(&["ls", "--status", "merged"]).await.unwrap();
    assert!(out.contains("No threads"), "no merged threads: {out}");
}

#[tokio::test]
async fn ls_reason_filter() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h
        .run(&["ls", "--reason", "review_requested"])
        .await
        .unwrap();
    assert!(
        out.contains("Spoon-Knife"),
        "review_requested should match PR: {out}"
    );
    assert!(
        !out.contains("Hello-World"),
        "subscribed thread should be excluded: {out}"
    );
}

#[tokio::test]
async fn ls_combined_filters() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Set follow-up on both
    h.run(&["set-follow-up", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    h.run(&["set-follow-up", "github:octocat/Spoon-Knife#42"])
        .await
        .unwrap();

    // Combine --follow-up with --reason
    let out = h
        .run(&["ls", "--follow-up", "--reason", "review_requested"])
        .await
        .unwrap();
    assert!(
        out.contains("Spoon-Knife"),
        "should match PR with follow-up + review_requested: {out}"
    );
    assert!(
        !out.contains("Hello-World"),
        "should exclude subscribed thread: {out}"
    );
}

#[tokio::test]
async fn ls_shows_labels() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["ls"]).await.unwrap();
    assert!(
        out.contains("{bug, help wanted}"),
        "expected issue labels in: {out}"
    );
    assert!(out.contains("{enhancement}"), "expected PR label in: {out}");
}

#[tokio::test]
async fn show_fetches_pr_review_comments() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Show the PR thread — should fetch review comments and reviews
    let out = h
        .get_thread_detail("github:octocat/Spoon-Knife#42", gh.base_url())
        .await
        .unwrap();

    assert!(
        out.contains("rename this variable"),
        "expected review comment in: {out}"
    );
    assert!(
        out.contains("LGTM with one nit"),
        "expected review body in: {out}"
    );
    assert!(
        out.contains("[review_comment]"),
        "expected review_comment kind in: {out}"
    );
    assert!(out.contains("[review]"), "expected review kind in: {out}");
    // Should include correct URLs
    assert!(
        out.contains("discussion_r"),
        "expected review comment URL in: {out}"
    );
    assert!(
        out.contains("pullrequestreview-"),
        "expected review URL in: {out}"
    );
}

#[tokio::test]
async fn show_content_fetches_review_comment() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    let out = h
        .show_content(
            "https://github.com/octocat/Spoon-Knife/pull/42#discussion_r1001",
            gh.base_url(),
        )
        .await
        .unwrap();
    assert!(
        out.contains("rename this variable"),
        "expected review comment body in: {out}"
    );
}

#[tokio::test]
async fn show_content_fetches_review() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    let out = h
        .show_content(
            "https://github.com/octocat/Spoon-Knife/pull/42#pullrequestreview-2001",
            gh.base_url(),
        )
        .await
        .unwrap();
    assert!(
        out.contains("LGTM with one nit"),
        "expected review body in: {out}"
    );
}

#[tokio::test]
async fn sync_populates_queue() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["queue"]).await.unwrap();
    // Search results and notifications should populate the queue
    assert!(
        out.contains("[assigned]"),
        "expected assigned reason in: {out}"
    );
}

#[tokio::test]
async fn queue_filters_by_reason() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h
        .run(&["queue", "--reason", "review_requested"])
        .await
        .unwrap();
    assert!(
        out.contains("[review_requested]"),
        "expected review_requested in: {out}"
    );

    let out = h.run(&["queue", "--reason", "nonexistent"]).await.unwrap();
    assert!(
        out.contains("Queue is empty"),
        "expected empty queue: {out}"
    );
}

#[tokio::test]
async fn queue_no_duplicates_on_resync() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    h.sync_once(gh.base_url()).await.unwrap();
    let out1 = h.run(&["queue"]).await.unwrap();
    let count1 = out1.lines().filter(|l| !l.is_empty()).count();

    // Sync again — upsert should not duplicate
    h.sync_once(gh.base_url()).await.unwrap();
    let out2 = h.run(&["queue"]).await.unwrap();
    let count2 = out2.lines().filter(|l| !l.is_empty()).count();

    assert_eq!(count1, count2, "queue should not duplicate on resync");
}

#[tokio::test]
async fn ls_includes_queue_items() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["ls"]).await.unwrap();
    assert!(
        out.contains("# assigned"),
        "expected assigned section in ls: {out}"
    );
    assert!(
        out.contains("# Notifications"),
        "expected Notifications section in ls: {out}"
    );
}

#[tokio::test]
async fn ls_section_flags() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // --section assigned only shows that section
    let out = h.run(&["ls", "--section", "assigned"]).await.unwrap();
    assert!(out.contains("# assigned"), "expected assigned: {out}");
    assert!(
        !out.contains("# Notifications"),
        "should not have Notifications: {out}"
    );

    // --notifications only shows Notifications section
    let out = h.run(&["ls", "--notifications"]).await.unwrap();
    assert!(
        out.contains("# Notifications"),
        "expected Notifications: {out}"
    );
    assert!(
        !out.contains("# assigned"),
        "should not have assigned: {out}"
    );
}

#[tokio::test]
async fn show_works_on_queue_only_item() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // "Assigned task" #99 comes from the queue (search API), not notifications.
    // show should work because sync_queue creates a github_threads row.
    let out = h
        .get_thread_detail("github:octocat/Hello-World#99", gh.base_url())
        .await
        .unwrap();
    assert!(
        out.contains("Assigned task"),
        "expected queue item title in show: {out}"
    );
}

#[tokio::test]
async fn queue_search_crud() {
    let h = test_support::TestHarness::new();

    // Defaults should be seeded
    let out = h.run(&["queue-search-list"]).await.unwrap();
    assert!(out.contains("assigned"), "expected default: {out}");
    assert!(out.contains("review_requested"), "expected default: {out}");

    // Add a custom search
    h.run(&[
        "queue-search-add",
        "fcp_pending",
        "org:rust-lang label:final-comment-period is:open",
    ])
    .await
    .unwrap();

    let out = h.run(&["queue-search-list"]).await.unwrap();
    assert!(out.contains("fcp_pending"), "expected custom search: {out}");

    // Remove it
    h.run(&["queue-search-remove", "fcp_pending"])
        .await
        .unwrap();

    let out = h.run(&["queue-search-list"]).await.unwrap();
    assert!(!out.contains("fcp_pending"), "should be removed: {out}");
    // Defaults still there
    assert!(out.contains("assigned"), "defaults should survive: {out}");
}

#[tokio::test]
async fn queue_add_and_dismiss() {
    let h = test_support::TestHarness::new();

    // Agent adds an item manually
    h.run(&["queue-add", "github:octocat/Hello-World#999", "monitoring"])
        .await
        .unwrap();

    let out = h.run(&["queue"]).await.unwrap();
    assert!(
        out.contains("Hello-World#999"),
        "expected added item: {out}"
    );
    assert!(out.contains("[monitoring]"), "expected reason: {out}");

    // Dismiss it
    h.run(&["queue-dismiss", "github:octocat/Hello-World#999"])
        .await
        .unwrap();

    let out = h.run(&["queue"]).await.unwrap();
    assert!(
        !out.contains("Hello-World#999"),
        "dismissed item should be hidden: {out}"
    );
}

#[tokio::test]
async fn queue_dismiss_prevents_auto_readd() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    // Sync to populate queue
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["queue"]).await.unwrap();
    assert!(
        out.contains("[assigned]"),
        "should have assigned items: {out}"
    );

    // Dismiss all assigned items for Hello-World#99
    h.run(&["queue-dismiss", "github:octocat/Hello-World#99"])
        .await
        .unwrap();

    // Sync again — dismissed item should not reappear
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["queue"]).await.unwrap();
    assert!(
        !out.contains("Hello-World#99"),
        "dismissed item should stay hidden after resync: {out}"
    );
}

#[tokio::test]
async fn queue_remove_hard_deletes() {
    let h = test_support::TestHarness::new();

    h.run(&["queue-add", "github:test/repo#1", "tracking"])
        .await
        .unwrap();

    h.run(&["queue-remove", "github:test/repo#1"])
        .await
        .unwrap();

    let out = h.run(&["queue"]).await.unwrap();
    assert!(
        !out.contains("test/repo#1"),
        "removed item should be gone: {out}"
    );
}

#[tokio::test]
async fn notifications_appear_in_queue() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["queue"]).await.unwrap();
    assert!(
        out.contains("[notification]"),
        "unread notifications should appear in queue: {out}"
    );
}

#[tokio::test]
async fn snooze_hides_from_ls() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    // Snooze a thread far in the future
    h.run(&[
        "snooze",
        "github:octocat/Hello-World#123",
        "2099-01-01T00:00:00Z",
    ])
    .await
    .unwrap();

    // Should be hidden from ls
    let out = h.run(&["ls"]).await.unwrap();
    assert!(
        !out.contains("Hello-World#123"),
        "snoozed thread should be hidden: {out}"
    );

    // Unsnooze
    h.run(&["unsnooze", "github:octocat/Hello-World#123"])
        .await
        .unwrap();

    let out = h.run(&["ls"]).await.unwrap();
    assert!(
        out.contains("Hello-World"),
        "unsnoozed thread should reappear: {out}"
    );
}
