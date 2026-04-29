use test_support::TestHarness;

#[tokio::test]
async fn note_roundtrip() {
    let h = TestHarness::new();
    h.run(&["note", "global", "hello", "world"]).await.unwrap();
    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("hello"), "expected 'hello' in: {out}");
}

#[tokio::test]
async fn notes_are_per_scope() {
    let h = TestHarness::new();
    h.run(&["note", "global", "Global pref", ""]).await.unwrap();
    h.run(&["note", "github:rust-lang", "Org note", "details"])
        .await
        .unwrap();
    h.run(&["note", "github:rust-lang/rust#123", "PR note", ""])
        .await
        .unwrap();

    // Each scope returns only its own note
    let out = h
        .run(&["notes", "github:rust-lang/rust#123"])
        .await
        .unwrap();
    assert!(out.contains("PR note"), "expected 'PR note' in: {out}");
    assert!(!out.contains("Org note"));
    assert!(!out.contains("Global pref"));

    let out = h.run(&["notes", "github:rust-lang"]).await.unwrap();
    assert!(out.contains("Org note"), "expected 'Org note' in: {out}");
    assert!(!out.contains("PR note"));
}

#[tokio::test]
async fn save_note_upserts() {
    let h = TestHarness::new();
    h.run(&["note", "global", "v1", ""]).await.unwrap();
    h.run(&["note", "global", "v2", "updated"]).await.unwrap();

    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("v2"), "expected 'v2' in: {out}");
    assert!(!out.contains("v1"), "should not contain 'v1' in: {out}");
}

#[tokio::test]
async fn delete_note() {
    let h = TestHarness::new();
    h.run(&["note", "global", "temp", ""]).await.unwrap();
    h.run(&["delete-note", "global"]).await.unwrap();

    let out = h.run(&["notes", "global"]).await.unwrap();
    assert!(out.contains("No note"), "expected 'No note' in: {out}");
}

#[tokio::test]
async fn list_all_notes() {
    let h = TestHarness::new();
    h.run(&["note", "global", "first", ""]).await.unwrap();
    h.run(&["note", "github:org", "second", ""]).await.unwrap();

    let out = h.run(&["notes"]).await.unwrap();
    assert!(out.contains("first"), "expected 'first' in: {out}");
    assert!(out.contains("second"), "expected 'second' in: {out}");
}

#[tokio::test]
async fn dump_includes_notes() {
    let h = TestHarness::new();
    h.run(&["note", "global", "hello", "world"]).await.unwrap();

    let out = h.run(&["dump"]).await.unwrap();
    let v: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["notes"].as_array().unwrap().len(), 1);
    assert_eq!(v["notes"][0]["summary"], "hello");
}

#[tokio::test]
async fn notes_with_parents() {
    let h = TestHarness::new();
    h.run(&["note", "global", "Global rule", ""]).await.unwrap();
    h.run(&["note", "github:rust-lang", "Org rule", ""])
        .await
        .unwrap();
    h.run(&["note", "github:rust-lang/rust", "Repo rule", ""])
        .await
        .unwrap();
    h.run(&["note", "github:rust-lang/rust#123", "Thread note", ""])
        .await
        .unwrap();

    // --with-parents from thread scope should return all 4
    let out = h
        .run(&["notes", "--with-parents", "github:rust-lang/rust#123"])
        .await
        .unwrap();
    assert!(
        out.contains("Thread note"),
        "expected thread note in: {out}"
    );
    assert!(out.contains("Repo rule"), "expected repo note in: {out}");
    assert!(out.contains("Org rule"), "expected org note in: {out}");
    assert!(
        out.contains("Global rule"),
        "expected global note in: {out}"
    );

    // --with-parents from repo scope should return 3 (no thread note)
    let out = h
        .run(&["notes", "--with-parents", "github:rust-lang/rust"])
        .await
        .unwrap();
    assert!(out.contains("Repo rule"));
    assert!(out.contains("Org rule"));
    assert!(out.contains("Global rule"));
    assert!(!out.contains("Thread note"));
}
