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

    /// Open a Gissyphus instance pointed at a fake GitHub server.
    pub async fn open_gissyphus(&self, base_url: &str) -> anyhow::Result<gissyphus::Gissyphus> {
        let db_path = std::path::PathBuf::from(self.db_path());
        gissyphus::Gissyphus::open(&db_path, base_url).await
    }

    /// Run one sync cycle against a fake GitHub server.
    pub async fn sync_once(&self, base_url: &str) -> anyhow::Result<()> {
        let mut g = self.open_gissyphus(base_url).await?;
        g.sync_once(|_| {}).await
    }

    /// Get thread detail, fetching from a fake GitHub server.
    pub async fn get_thread_detail(&self, scope: &str, base_url: &str) -> anyhow::Result<String> {
        let mut g = self.open_gissyphus(base_url).await?;
        g.dispatch(&gissyphus::config::ToolCommand::Show {
            scope: scope.to_string(),
        })
        .await
    }

    /// Fetch verbatim content from a GitHub URL via a fake GitHub server.
    pub async fn show_content(&self, url: &str, base_url: &str) -> anyhow::Result<String> {
        let mut g = self.open_gissyphus(base_url).await?;
        g.dispatch(&gissyphus::config::ToolCommand::ShowContent {
            url: url.to_string(),
        })
        .await
    }
}
