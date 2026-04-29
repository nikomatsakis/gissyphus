use test_support::TestHarness;
/// Live tests require a real agent and are run manually:
///   cargo test -p gissyphus --test e2e_live -- --ignored
use test_support::fake_github::FakeGitHub;

#[tokio::test]
#[ignore] // requires real agent
async fn live_agent_whats_new() {
    let h = TestHarness::new();
    let gh = FakeGitHub::start().await;
    h.sync_once(gh.base_url()).await.unwrap();

    let out = h.run(&["ls"]).await.unwrap();
    assert!(out.contains("Hello-World"));
}
