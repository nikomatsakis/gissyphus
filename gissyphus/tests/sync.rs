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
    assert!(out.contains("(open)"), "expected status in show: {out}");
}
