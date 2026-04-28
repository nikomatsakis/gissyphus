mod acp;
mod config;
mod tui;

use clap::Parser;
use config::{Cli, Config};
use tokio::sync::mpsc;
use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

fn setup_logging() -> WorkerGuard {
    let log_dir = dirs::cache_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("gissyphus");
    std::fs::create_dir_all(&log_dir).ok();

    let log_path = log_dir.join("gissyphus.log");

    // Redirect process stderr to the log file so that child processes
    // (spawned by acpr with Stdio::inherit) don't corrupt the TUI.
    if let Ok(stderr_file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
    {
        use std::os::unix::io::IntoRawFd;
        unsafe {
            libc::dup2(stderr_file.into_raw_fd(), 2);
        }
    }

    let file_appender = tracing_appender::rolling::never(&log_dir, "gissyphus.log");
    let (non_blocking, guard) = tracing_appender::non_blocking(file_appender);

    tracing_subscriber::fmt()
        .with_writer(non_blocking)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("debug")),
        )
        .with_ansi(false)
        .init();

    tracing::info!("gissyphus starting, log at {}", log_path.display());
    guard
}

fn main() -> anyhow::Result<()> {
    let _log_guard = setup_logging();
    let cli = Cli::parse();
    let agent_config = Config::load(&cli)?;

    let log_path = dirs::cache_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("gissyphus")
        .join("gissyphus.log");

    // Channels bridging the async ACP session and the sync TUI
    let (screen_tx, mut screen_rx) = mpsc::unbounded_channel();
    let (prompt_tx, prompt_rx) = mpsc::unbounded_channel();
    let (chat_tx, mut chat_rx) = mpsc::unbounded_channel();

    // Spawn the ACP session on a background tokio runtime
    let rt = tokio::runtime::Runtime::new()?;
    rt.spawn(async move {
        if let Err(e) = acp::run_session(agent_config, screen_tx, prompt_rx, chat_tx.clone()).await
        {
            tracing::error!("ACP session error: {e:#}");
            let _ = chat_tx.send(acp::ChatMessage::Error(format!("{e:#}")));
        }
    });

    // Run the TUI on the main thread
    tui::run(&mut screen_rx, &prompt_tx, &mut chat_rx, &log_path)
}
