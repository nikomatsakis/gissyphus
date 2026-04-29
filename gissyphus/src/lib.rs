pub mod acp;
pub mod config;
pub mod db;
pub mod github;
pub mod sync;
pub mod tools;

use std::path::Path;

/// Run a gissyphus CLI command. Returns the output as a string.
pub async fn run(args: &[&str]) -> anyhow::Result<String> {
    use clap::Parser;

    let full_args: Vec<&str> = std::iter::once("gissyphus")
        .chain(args.iter().copied())
        .collect();
    let cli = config::Cli::try_parse_from(full_args)?;
    let db_path = cli.db_path();

    match &cli.command {
        Some(config::Command::Acp { agent_mode, .. }) => {
            if *agent_mode {
                anyhow::bail!("acp --agent-mode is not yet implemented");
            }
            let agent_config = config::FileConfig::load(&cli)?;
            acp::run_session(agent_config).await?;
            Ok(String::new())
        }
        Some(cmd) => dispatch(cmd, &db_path).await,
        None => Ok("gissyphus: no subcommand specified".to_string()),
    }
}

async fn dispatch(cmd: &config::Command, db_path: &Path) -> anyhow::Result<String> {
    let mut db = db::open(db_path).await?;

    match cmd {
        config::Command::Acp { .. } => unreachable!("handled in run()"),
        config::Command::Ls { scope } => {
            let items = tools::query_activity(&mut db, scope.as_deref()).await?;
            if items.is_empty() {
                return Ok("No threads.\n".to_string());
            }
            let mut out = String::new();
            for t in &items {
                let num = t
                    .subject_number
                    .map(|n| format!("#{n}"))
                    .unwrap_or_default();
                let unread = if t.unread { "●" } else { " " };
                let note = t
                    .note_summary
                    .as_deref()
                    .map(|s| format!(" — {s}"))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "{unread} {}/{num} {} [{}]{note}\n",
                    t.repo, t.subject_title, t.reason
                ));
            }
            Ok(out)
        }
        config::Command::Show { scope } => {
            // For CLI usage, we don't have GitHub credentials readily available.
            // Pass None to skip fetching — just show cached data.
            // In real usage, the MCP tool would pass the base_url and token.
            let detail = tools::get_thread_detail(&mut db, scope, None, None).await?;
            let mut out = format!(
                "{} {} — {} [{}]\n",
                detail.repo,
                detail
                    .subject_number
                    .map(|n| format!("#{n}"))
                    .unwrap_or_default(),
                detail.subject_title,
                detail.reason
            );
            if let Some(note) = &detail.note {
                out.push_str(&format!("Note: {}\n", note.summary));
                if !note.details.is_empty() {
                    out.push_str(&format!("  {}\n", note.details));
                }
            }
            if detail.events.is_empty() {
                out.push_str("No events cached.\n");
            } else {
                for e in &detail.events {
                    let author = e.author.as_deref().unwrap_or("unknown");
                    let body_preview = e
                        .body
                        .as_deref()
                        .unwrap_or("")
                        .chars()
                        .take(80)
                        .collect::<String>();
                    out.push_str(&format!(
                        "  [{}] {} ({}): {}\n",
                        e.kind, author, e.created_at, body_preview
                    ));
                }
            }
            Ok(out)
        }
        config::Command::Note {
            scope,
            summary,
            details,
        } => {
            let details = details.as_deref().unwrap_or("");
            let note = tools::save_note(&mut db, scope, summary, details).await?;
            Ok(format!("Saved note at {}: {}", note.scope, note.summary))
        }
        config::Command::Notes { scope } => match scope {
            Some(s) => match tools::get_notes(&mut db, s).await? {
                Some(note) => {
                    let mut out = format!("[{}] {}\n", note.scope, note.summary);
                    if !note.details.is_empty() {
                        out.push_str(&note.details);
                        out.push('\n');
                    }
                    Ok(out)
                }
                None => Ok(format!("No note at scope: {s}\n")),
            },
            None => {
                let notes = tools::list_notes(&mut db).await?;
                if notes.is_empty() {
                    return Ok("No notes.\n".to_string());
                }
                let mut out = String::new();
                for n in &notes {
                    out.push_str(&format!("[{}] {}\n", n.scope, n.summary));
                }
                Ok(out)
            }
        },
        config::Command::DeleteNote { scope } => {
            tools::delete_notes(&mut db, scope).await?;
            Ok(format!("Deleted note at scope: {scope}\n"))
        }
        config::Command::Log => {
            let entries = tools::get_activity_log(&mut db).await?;
            if entries.is_empty() {
                return Ok("No activity.\n".to_string());
            }
            let mut out = String::new();
            for e in &entries {
                let scope = e.scope.as_deref().unwrap_or("-");
                let detail = e.detail.as_deref().unwrap_or("");
                out.push_str(&format!(
                    "{} {} {} {}\n",
                    e.timestamp, e.action, scope, detail
                ));
            }
            Ok(out)
        }
        config::Command::Dump => {
            let notes = tools::list_notes(&mut db).await?;
            let notes_json: Vec<serde_json::Value> = notes
                .iter()
                .map(|n| {
                    serde_json::json!({
                        "scope": n.scope,
                        "summary": n.summary,
                        "details": n.details,
                        "created_at": n.created_at,
                        "updated_at": n.updated_at,
                    })
                })
                .collect();
            let dump = serde_json::json!({ "notes": notes_json });
            Ok(serde_json::to_string_pretty(&dump)?)
        }
    }
}
