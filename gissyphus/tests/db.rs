use test_support::TestHarness;

#[tokio::test]
async fn open_db_succeeds() {
    let h = TestHarness::new();
    let db_path = std::path::PathBuf::from(h.db_path());
    let _db = gissyphus::db::open(&db_path).await.unwrap();
}

#[tokio::test]
async fn note_crud_via_db() {
    use gissyphus::db::{ActivityLog, Note};

    let h = TestHarness::new();
    let db_path = std::path::PathBuf::from(h.db_path());
    let mut db = gissyphus::db::open(&db_path).await.unwrap();

    // Create a note
    let now = "2025-01-01T00:00:00Z".to_string();
    let note = Note::create()
        .scope("global")
        .summary("test note")
        .details("")
        .created_at(&now)
        .updated_at(&now)
        .exec(&mut db)
        .await
        .unwrap();

    assert_eq!(note.scope, "global");
    assert_eq!(note.summary, "test note");

    // Read it back
    let found = Note::get_by_id(&mut db, &note.id).await.unwrap();
    assert_eq!(found.summary, "test note");

    // Create an activity log entry
    let log = ActivityLog::create()
        .timestamp(&now)
        .action("noted")
        .scope("global")
        .detail("test")
        .exec(&mut db)
        .await
        .unwrap();

    assert_eq!(log.action, "noted");
}
