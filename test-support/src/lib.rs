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

    /// Run one sync cycle against a fake GitHub server.
    pub async fn sync_once(&self, base_url: &str, token: &str) -> anyhow::Result<()> {
        let db_path = std::path::PathBuf::from(self.db_path());
        let mut db = gissyphus::db::open(&db_path).await?;
        gissyphus::sync::sync_once(&mut db, base_url, token).await
    }

    /// Get thread detail, fetching from a fake GitHub server.
    pub async fn get_thread_detail(
        &self,
        scope: &str,
        base_url: &str,
        token: &str,
    ) -> anyhow::Result<gissyphus::tools::ThreadDetail> {
        let db_path = std::path::PathBuf::from(self.db_path());
        let mut db = gissyphus::db::open(&db_path).await?;
        gissyphus::tools::get_thread_detail(&mut db, scope, Some(base_url), Some(token)).await
    }
}
