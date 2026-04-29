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
