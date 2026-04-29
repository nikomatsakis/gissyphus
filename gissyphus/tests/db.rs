use test_support::TestHarness;

#[tokio::test]
async fn open_db_succeeds() {
    let h = TestHarness::new();
    // Just opening a Gissyphus instance exercises DB creation
    let _g = h.open_gissyphus("http://localhost:0").await.unwrap();
}

#[tokio::test]
async fn note_crud_via_cli() {
    let h = TestHarness::new();

    // Create a note
    let out = h.run(&["note", "global", "test note", ""]).await.unwrap();
    assert!(out.contains("test note"));

    // Read it back
    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("test note"));
}
