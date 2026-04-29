pub mod fake_github;

use tempfile::TempDir;

pub struct TestHarness {
    dir: TempDir,
}

impl TestHarness {
    pub fn new() -> Self {
        Self {
            dir: TempDir::new().unwrap(),
        }
    }

    pub fn db_path(&self) -> String {
        self.dir.path().join("gissyphus.db").display().to_string()
    }

    pub async fn run(&self, args: &[&str]) -> anyhow::Result<String> {
        let db = self.db_path();
        let mut full_args: Vec<&str> = vec!["--db", &db];
        full_args.extend_from_slice(args);
        gissyphus::run(&full_args).await
    }
}
