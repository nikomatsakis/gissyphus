pub mod config;
pub mod db;

use std::path::PathBuf;

/// Run a gissyphus CLI command. Returns the output as a string.
/// Used by both main.rs and integration tests.
pub async fn run(args: &[&str]) -> anyhow::Result<String> {
    use clap::Parser;

    // Build a full argv: ["gissyphus", ...args]
    let full_args: Vec<&str> = std::iter::once("gissyphus")
        .chain(args.iter().copied())
        .collect();
    let cli = config::Cli::try_parse_from(full_args)?;
    let db_path = cli.db_path();

    // Ensure parent dir exists
    if let Some(parent) = db_path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    dispatch(&cli, &db_path).await
}

async fn dispatch(cli: &config::Cli, db_path: &PathBuf) -> anyhow::Result<String> {
    // For now, just return a placeholder. Step 1c/1d will wire real subcommands.
    let _ = (cli, db_path);
    Ok("no subcommand".to_string())
}
