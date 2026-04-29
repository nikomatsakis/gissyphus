mod acp;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_subscriber::EnvFilter;

fn setup_logging() -> WorkerGuard {
    let log_dir = dirs::cache_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("gissyphus");
    std::fs::create_dir_all(&log_dir).ok();

    let log_path = log_dir.join("gissyphus.log");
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

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args_ref: Vec<&str> = args.iter().map(|s| s.as_str()).collect();

    let rt = tokio::runtime::Runtime::new()?;
    let output = rt.block_on(gissyphus::run(&args_ref))?;
    print!("{output}");
    Ok(())
}
