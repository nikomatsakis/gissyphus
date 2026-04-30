use test_support::TestHarness;

#[tokio::test]
async fn open_db_succeeds() {
    let h = TestHarness::new();
    let _g = h.open_gissyphus("http://localhost:0").await.unwrap();
}

#[tokio::test]
async fn note_crud_via_cli() {
    let h = TestHarness::new();

    let out = h.run(&["note", "global", "test note", ""]).await.unwrap();
    assert!(out.contains("test note"));

    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("test note"));
}

#[tokio::test]
async fn schema_version_fresh_db() {
    let h = TestHarness::new();
    let db_path = h.db_path();

    // Fresh DB should create schema and set version
    let _g = h.open_gissyphus("http://localhost:0").await.unwrap();

    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let version: i32 = conn
        .query_row("SELECT version FROM schema_version", [], |row| row.get(0))
        .unwrap();
    assert!(version > 0, "version should be set");
}

#[tokio::test]
async fn schema_version_current_is_noop() {
    let h = TestHarness::new();

    // Open once to create
    {
        let mut g = h.open_gissyphus("http://localhost:0").await.unwrap();
        g.dispatch(&gissyphus::config::ToolCommand::Note {
            scope: "global".to_string(),
            summary: "survive".to_string(),
            details: None,
        })
        .await
        .unwrap();
    }

    // Open again — data should survive (same version)
    {
        let mut g = h.open_gissyphus("http://localhost:0").await.unwrap();
        let out = g
            .dispatch(&gissyphus::config::ToolCommand::Notes {
                scope: Some("global".to_string()),
                with_parents: false,
            })
            .await
            .unwrap();
        assert!(out.contains("survive"), "data should survive: {out}");
    }
}

#[tokio::test]
async fn schema_version_mismatch_migrates_data() {
    let h = TestHarness::new();
    let db_path = h.db_path();

    // Open once to create and add data
    {
        let mut g = h.open_gissyphus("http://localhost:0").await.unwrap();
        g.dispatch(&gissyphus::config::ToolCommand::Note {
            scope: "global".to_string(),
            summary: "survive migration".to_string(),
            details: None,
        })
        .await
        .unwrap();
    }

    // Tamper with the version to simulate old schema
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute("UPDATE schema_version SET version = 1", [])
            .unwrap();
    }

    // Open again — should migrate, preserving notes
    {
        let mut g = h.open_gissyphus("http://localhost:0").await.unwrap();
        let out = g
            .dispatch(&gissyphus::config::ToolCommand::Notes {
                scope: Some("global".to_string()),
                with_parents: false,
            })
            .await
            .unwrap();
        assert!(
            out.contains("survive migration"),
            "data should survive migration: {out}"
        );
    }

    // Verify backup file was created
    let backup = std::path::PathBuf::from(&db_path).with_extension("v1.db");
    assert!(backup.exists(), "backup file should exist");
}

#[tokio::test]
async fn schema_version_missing_table_nukes_db() {
    let h = TestHarness::new();
    let db_path = h.db_path();

    // Create a DB file with no schema_version table (simulates pre-versioning DB)
    {
        let conn = rusqlite::Connection::open(&db_path).unwrap();
        conn.execute_batch("CREATE TABLE dummy (id INTEGER PRIMARY KEY)")
            .unwrap();
    }

    // Open should nuke and recreate
    let _g = h.open_gissyphus("http://localhost:0").await.unwrap();

    // Verify schema_version exists now
    let conn = rusqlite::Connection::open(&db_path).unwrap();
    let version: i32 = conn
        .query_row("SELECT version FROM schema_version", [], |row| row.get(0))
        .unwrap();
    assert!(version > 0);
}
