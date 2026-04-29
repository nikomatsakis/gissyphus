use test_support::fake_github::FakeGitHub;

#[tokio::test]
async fn parse_notifications_into_threads() {
    let gh = FakeGitHub::start().await;
    let threads = gissyphus::github::poll_notifications(gh.base_url(), "fake-token")
        .await
        .unwrap();
    assert_eq!(threads.len(), 2);
    assert_eq!(threads[0].repo, "octocat/Hello-World");
    assert_eq!(threads[0].subject_type, "Issue");
    assert_eq!(threads[0].subject_number, Some(123));
    assert_eq!(threads[0].github_id, "1");
    assert_eq!(threads[1].repo, "octocat/Spoon-Knife");
    assert_eq!(threads[1].subject_type, "PullRequest");
    assert_eq!(threads[1].subject_number, Some(42));
    assert!(gh.was_called("GET /notifications"));
}

#[tokio::test]
async fn sync_upserts_threads() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;

    h.sync_once(gh.base_url(), "fake-token").await.unwrap();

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
    h.sync_once(gh.base_url(), "fake-token").await.unwrap();
    let out2 = h.run(&["ls"]).await.unwrap();
    // Count lines — should be same as before (2 threads)
    let count1 = out.lines().filter(|l| !l.is_empty()).count();
    let count2 = out2.lines().filter(|l| !l.is_empty()).count();
    assert_eq!(count1, count2, "sync should not duplicate threads");
}

#[tokio::test]
async fn ls_filters_by_scope() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url(), "fake-token").await.unwrap();

    // Filter to just octocat/Hello-World
    let out = h.run(&["ls", "github:octocat/Hello-World"]).await.unwrap();
    assert!(
        out.contains("Hello-World"),
        "expected Hello-World in: {out}"
    );
    assert!(
        !out.contains("Spoon-Knife"),
        "should not contain Spoon-Knife in: {out}"
    );

    // Filter to octocat org — should match both
    let out = h.run(&["ls", "github:octocat"]).await.unwrap();
    assert!(out.contains("Hello-World"));
    assert!(out.contains("Spoon-Knife"));

    // Filter to specific thread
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
    h.sync_once(gh.base_url(), "fake-token").await.unwrap();

    // Save a note for a thread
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
    h.sync_once(gh.base_url(), "fake-token").await.unwrap();

    // "github:octocat/Hello" should NOT match "github:octocat/Hello-World#123"
    // because the next char after "Hello" is '-', not a delimiter
    let out = h.run(&["ls", "github:octocat/Hello"]).await.unwrap();
    assert!(
        out.contains("No threads"),
        "partial match should not work: {out}"
    );
}

#[tokio::test]
async fn fetch_issue_comments() {
    let gh = FakeGitHub::start().await;
    let comments = gissyphus::github::fetch_issue_comments(
        gh.base_url(),
        "fake-token",
        "octocat",
        "Hello-World",
        123,
    )
    .await
    .unwrap();
    assert_eq!(comments.len(), 2);
    assert_eq!(comments[0].author.as_deref(), Some("octocat"));
    assert!(comments[0].body.contains("great issue"));
    assert_eq!(comments[1].author.as_deref(), Some("hubot"));
}

#[tokio::test]
async fn get_thread_detail_fetches_and_caches() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url(), "fake-token").await.unwrap();

    let detail = h
        .get_thread_detail(
            "github:octocat/Hello-World#123",
            gh.base_url(),
            "fake-token",
        )
        .await
        .unwrap();

    assert_eq!(detail.subject_title, "Greetings");
    assert_eq!(detail.events.len(), 2);
    assert_eq!(detail.events[0].kind, "comment");
    assert_eq!(detail.events[0].author.as_deref(), Some("octocat"));

    // Verify "viewed" was logged
    let out = h.run(&["log"]).await.unwrap();
    assert!(out.contains("viewed"), "expected 'viewed' in log: {out}");
}

#[tokio::test]
async fn show_command_displays_thread() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url(), "fake-token").await.unwrap();

    // First fetch detail to populate events
    h.get_thread_detail(
        "github:octocat/Hello-World#123",
        gh.base_url(),
        "fake-token",
    )
    .await
    .unwrap();

    // Now show via CLI (no GitHub fetch, uses cached events)
    let out = h
        .run(&["show", "github:octocat/Hello-World#123"])
        .await
        .unwrap();
    assert!(out.contains("Greetings"), "expected title in: {out}");
    assert!(out.contains("octocat"), "expected author in: {out}");
    assert!(
        out.contains("great issue"),
        "expected comment body in: {out}"
    );
}

#[tokio::test]
async fn log_command_shows_activity() {
    let h = test_support::TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url(), "fake-token").await.unwrap();

    // Save a note (logs "noted")
    h.run(&["note", "github:octocat/Hello-World#123", "Looks good", ""])
        .await
        .unwrap();

    // View a thread (logs "viewed")
    h.get_thread_detail(
        "github:octocat/Hello-World#123",
        gh.base_url(),
        "fake-token",
    )
    .await
    .unwrap();

    let out = h.run(&["log"]).await.unwrap();
    assert!(out.contains("noted"), "expected 'noted' in: {out}");
    assert!(out.contains("viewed"), "expected 'viewed' in: {out}");
}
