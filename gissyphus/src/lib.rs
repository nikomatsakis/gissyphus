pub mod config;

mod acp;
mod db;
mod github;
mod mcp;
pub mod serve;
mod sync;
mod tools;

use std::path::Path;
use std::sync::Arc;

use toasty::Db;
use tokio::sync::Mutex;

/// Central state for gissyphus. Owns the database and GitHub base URL.
pub struct Gissyphus {
    db: Db,
    github_base_url: String,
    change_tx: Option<tokio::sync::broadcast::Sender<()>>,
}

impl Gissyphus {
    /// Open (or create) a Gissyphus instance with the given database path and GitHub base URL.
    pub async fn open(db_path: &Path, github_base_url: &str) -> anyhow::Result<Self> {
        let db = db::open(db_path).await?;
        Ok(Self {
            db,
            github_base_url: github_base_url.to_string(),
            change_tx: None,
        })
    }

    /// Set a broadcast sender that fires after DB mutations.
    pub fn set_change_notifier(&mut self, tx: tokio::sync::broadcast::Sender<()>) {
        self.change_tx = Some(tx);
    }

    fn notify_change(&self) {
        if let Some(tx) = &self.change_tx {
            let _ = tx.send(());
        }
    }

    /// Dispatch a tool command and return the output as a string.
    pub async fn dispatch(&mut self, cmd: &config::ToolCommand) -> anyhow::Result<String> {
        let result = self.dispatch_inner(cmd).await;
        self.notify_change();
        result
    }

    async fn dispatch_inner(&mut self, cmd: &config::ToolCommand) -> anyhow::Result<String> {
        use config::ToolCommand;
        match cmd {
            ToolCommand::Ls {
                scope,
                since,
                unread,
                follow_up,
                status,
                label,
                reason,
                notifications,
                section,
            } => {
                let items =
                    tools::query_activity(&mut self.db, scope.as_deref(), since.as_deref()).await?;

                // Apply filter flags (AND combination)
                let items: Vec<_> = items
                    .into_iter()
                    .filter(|t| {
                        // Hide snoozed items by default
                        if tools::is_snoozed(t.snoozed_until.as_deref()) {
                            return false;
                        }
                        if *unread && t.unread_events == 0 {
                            return false;
                        }
                        if *follow_up && !t.has_follow_up {
                            return false;
                        }
                        if let Some(s) = status {
                            if t.subject_status.as_deref() != Some(s.as_str()) {
                                return false;
                            }
                        }
                        if let Some(l) = label {
                            if !t.labels.iter().any(|lab| lab == l) {
                                return false;
                            }
                        }
                        if let Some(r) = reason {
                            if t.reason != *r {
                                return false;
                            }
                        }
                        true
                    })
                    .collect();

                if items.is_empty() {
                    return Ok("No threads.\n".to_string());
                }

                // Load saved searches for dynamic queue sections
                let searches = tools::list_saved_searches(&mut self.db).await?;

                // Determine which sections to show
                let show_notif = *notifications || section.is_none();
                let show_section =
                    |name: &str| section.as_ref().map_or(!*notifications, |s| s == name);

                let mut out = String::new();
                let mut any_output = false;

                if show_notif {
                    let notif_items: Vec<_> =
                        items.iter().filter(|t| t.from_notification).collect();
                    if !notif_items.is_empty() {
                        out.push_str("# Notifications\n\n");
                        for t in &notif_items {
                            out.push_str(&format_item(t));
                        }
                        out.push('\n');
                        any_output = true;
                    }
                }

                for search in &searches {
                    if !show_section(&search.name) {
                        continue;
                    }
                    let section_items: Vec<_> = items
                        .iter()
                        .filter(|t| t.queue_reasons.iter().any(|r| r == &search.name))
                        .collect();
                    if !section_items.is_empty() {
                        // Title-case the search name for the header
                        let title = search.name.replace('_', " ");
                        out.push_str(&format!("# {title}\n\n"));
                        for t in &section_items {
                            out.push_str(&format_item(t));
                        }
                        out.push('\n');
                        any_output = true;
                    }
                }

                if !any_output {
                    return Ok("No threads.\n".to_string());
                }
                Ok(out)
            }
            ToolCommand::Show { scope } => {
                let detail =
                    tools::get_thread_detail(&mut self.db, scope, &self.github_base_url).await?;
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
                if let Some(status) = &detail.subject_status {
                    out.push_str(&format!("Status: {status}\n"));
                }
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
                        let body = e.body.as_deref().unwrap_or("");
                        let num = detail.subject_number.unwrap_or(0);
                        let url = e.github_id.as_ref().map(|id| {
                            let kind_path = if detail.subject_type == "PullRequest" {
                                "pull"
                            } else {
                                "issues"
                            };
                            match e.kind.as_str() {
                                "review_comment" => format!(
                                    "https://github.com/{}/{kind_path}/{num}#discussion_r{id}",
                                    detail.repo
                                ),
                                "review" => format!(
                                    "https://github.com/{}/{kind_path}/{num}#pullrequestreview-{id}",
                                    detail.repo
                                ),
                                _ => format!(
                                    "https://github.com/{}/issues/{num}#issuecomment-{id}",
                                    detail.repo
                                ),
                            }
                        });
                        let url_str = url
                            .as_deref()
                            .map(|u| format!("\n    {u}"))
                            .unwrap_or_default();
                        out.push_str(&format!(
                            "  [{}] {} ({}): {}{url_str}\n",
                            e.kind, author, e.created_at, body
                        ));
                    }
                }
                Ok(out)
            }
            ToolCommand::Note {
                scope,
                summary,
                details,
            } => {
                let details = details.as_deref().unwrap_or("");
                let note = tools::save_note(&mut self.db, scope, summary, details).await?;
                Ok(format!("Saved note at {}: {}", note.scope, note.summary))
            }
            ToolCommand::Notes {
                scope,
                with_parents,
            } => match scope {
                Some(s) if *with_parents => {
                    let notes = tools::get_notes_with_parents(&mut self.db, s).await?;
                    if notes.is_empty() {
                        return Ok(format!("No notes at or above scope: {s}\n"));
                    }
                    let mut out = String::new();
                    for n in &notes {
                        out.push_str(&format!("[{}] {}\n", n.scope, n.summary));
                        if !n.details.is_empty() {
                            out.push_str(&format!("  {}\n", n.details));
                        }
                    }
                    Ok(out)
                }
                Some(s) => match tools::get_notes(&mut self.db, s).await? {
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
                    let notes = tools::list_notes(&mut self.db).await?;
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
            ToolCommand::DeleteNote { scope } => {
                tools::delete_notes(&mut self.db, scope).await?;
                Ok(format!("Deleted note at scope: {scope}\n"))
            }
            ToolCommand::Log { since, limit } => {
                let entries =
                    tools::get_activity_log(&mut self.db, since.as_deref(), *limit).await?;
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
            ToolCommand::ClearCache { scope } => {
                tools::clear_cache(&mut self.db, scope).await?;
                Ok(format!("Cleared cache for: {scope}\n"))
            }
            ToolCommand::MarkRead { scope } => {
                let msg = tools::mark_read(&mut self.db, scope).await?;
                Ok(format!("{msg}\n"))
            }
            ToolCommand::SetFollowUp { scope } => {
                let msg = tools::set_follow_up(&mut self.db, scope, true).await?;
                Ok(format!("{msg}\n"))
            }
            ToolCommand::ClearFollowUp { scope } => {
                let msg = tools::set_follow_up(&mut self.db, scope, false).await?;
                Ok(format!("{msg}\n"))
            }
            ToolCommand::SetSummary { scope, text } => {
                let msg = tools::set_summary(&mut self.db, scope, text).await?;
                Ok(format!("{msg}\n"))
            }
            ToolCommand::Snooze { scope, until } => {
                let msg = tools::snooze(&mut self.db, scope, until).await?;
                Ok(format!("{msg}\n"))
            }
            ToolCommand::Unsnooze { scope } => {
                let msg = tools::unsnooze(&mut self.db, scope).await?;
                Ok(format!("{msg}\n"))
            }
            ToolCommand::ShowContent { url } => {
                let content = github::fetch_content_by_url(&self.github_base_url, url).await?;
                let author = content.author.as_deref().unwrap_or("unknown");
                Ok(format!(
                    "---\n### [{} by @{author}]({url})\n\n{}\n---\n",
                    content.content_type, content.body
                ))
            }
            ToolCommand::Sync => {
                self.sync_once(|msg| eprintln!("{msg}")).await?;
                Ok("Synced.\n".to_string())
            }
            ToolCommand::QueueAdd { scope, reason } => {
                tools::queue_add(&mut self.db, scope, reason).await?;
                Ok(format!("Added to queue: {scope} [{reason}]\n"))
            }
            ToolCommand::QueueDismiss { scope } => {
                tools::queue_dismiss(&mut self.db, scope).await?;
                Ok(format!("Dismissed: {scope}\n"))
            }
            ToolCommand::QueueRemove { scope } => {
                tools::queue_remove(&mut self.db, scope).await?;
                Ok(format!("Removed from queue: {scope}\n"))
            }
            ToolCommand::Queue { reason } => {
                let items = tools::list_queue(&mut self.db, reason.as_deref()).await?;
                if items.is_empty() {
                    return Ok("Queue is empty.\n".to_string());
                }
                let mut out = String::new();
                for q in &items {
                    let auto = if q.auto_managed { " (auto)" } else { "" };
                    out.push_str(&format!("  {} [{}]{auto}\n", q.scope, q.reason));
                }
                Ok(out)
            }
            ToolCommand::Dump => {
                let notes = tools::list_notes(&mut self.db).await?;
                let threads = tools::list_threads(&mut self.db).await?;
                let events = tools::list_events(&mut self.db).await?;
                let activity = tools::list_activity_log(&mut self.db).await?;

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
                let threads_json: Vec<serde_json::Value> = threads
                    .iter()
                    .map(|t| {
                        serde_json::json!({
                            "github_id": t.github_id,
                            "repo": t.repo,
                            "subject_type": t.subject_type,
                            "subject_number": t.subject_number,
                            "subject_title": t.subject_title,
                            "reason": t.reason,
                            "unread": t.unread,
                            "updated_at": t.updated_at,
                            "our_last_seen": t.our_last_seen,
                        })
                    })
                    .collect();
                let events_json: Vec<serde_json::Value> = events
                    .iter()
                    .map(|e| {
                        serde_json::json!({
                            "thread_id": e.thread_id,
                            "kind": e.kind,
                            "author": e.author,
                            "body": e.body,
                            "github_id": e.github_id,
                            "created_at": e.created_at,
                        })
                    })
                    .collect();
                let activity_json: Vec<serde_json::Value> = activity
                    .iter()
                    .map(|a| {
                        serde_json::json!({
                            "timestamp": a.timestamp,
                            "action": a.action,
                            "scope": a.scope,
                            "detail": a.detail,
                        })
                    })
                    .collect();
                let dump = serde_json::json!({
                    "notes": notes_json,
                    "threads": threads_json,
                    "events": events_json,
                    "activity_log": activity_json,
                });
                Ok(serde_json::to_string_pretty(&dump)?)
            }
            ToolCommand::QueueSearchAdd { name, query } => {
                tools::add_saved_search(&mut self.db, name, query).await?;
                Ok(format!("Added search '{name}': {query}\n"))
            }
            ToolCommand::QueueSearchList => {
                let searches = tools::list_saved_searches(&mut self.db).await?;
                if searches.is_empty() {
                    return Ok("No saved searches.\n".to_string());
                }
                let mut out = String::new();
                for s in &searches {
                    out.push_str(&format!("  {} — {}\n", s.name, s.query));
                }
                Ok(out)
            }
            ToolCommand::QueueSearchRemove { name } => {
                tools::remove_saved_search(&mut self.db, name).await?;
                Ok(format!("Removed search '{name}'\n"))
            }
        }
    }

    /// Run one sync cycle: poll notifications and upsert into the database.
    pub async fn sync_once(&mut self, progress: impl Fn(&str)) -> anyhow::Result<()> {
        let result = sync::sync_once(&mut self.db, &self.github_base_url, progress).await;
        self.notify_change();
        result
    }

    /// Query threads and notes for the REST API.
    pub async fn query_api(
        &mut self,
        scope: Option<&str>,
    ) -> anyhow::Result<(Vec<tools::ActivityItem>, Vec<(String, String, String)>)> {
        let items = tools::query_activity(&mut self.db, scope, None).await?;
        let notes = tools::list_notes(&mut self.db).await?;
        let notes_out: Vec<(String, String, String)> = notes
            .into_iter()
            .map(|n| (n.scope, n.summary, n.details))
            .collect();
        Ok((items, notes_out))
    }

    /// Build an MCP server backed by this Gissyphus instance.
    /// Pass `None` for standalone MCP, `Some(tx)` for ACP display notifications.
    pub fn build_mcp_server<R: agent_client_protocol::Role>(
        gissyphus: Arc<Mutex<Self>>,
        display_tx: mcp::DisplaySender,
    ) -> agent_client_protocol::mcp_server::McpServer<
        R,
        impl agent_client_protocol::RunWithConnectionTo<R>,
    > {
        mcp::build_mcp_server(gissyphus, display_tx)
    }
}

/// Wrapper to implement WriteEvent for TraceHandle.
struct TraceHandleWriter(agent_client_protocol_trace_viewer::TraceHandle);

impl agent_client_protocol_conductor::trace::WriteEvent for TraceHandleWriter {
    fn write_event(
        &mut self,
        event: &agent_client_protocol_conductor::trace::TraceEvent,
    ) -> std::io::Result<()> {
        let value = serde_json::to_value(event).map_err(std::io::Error::other)?;
        self.0.push(value);
        Ok(())
    }
}

type StdioByteStreams = agent_client_protocol::ByteStreams<
    tokio_util::compat::Compat<tokio::io::Stdout>,
    tokio_util::compat::Compat<tokio::io::Stdin>,
>;

fn stdio_byte_streams() -> StdioByteStreams {
    use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};
    agent_client_protocol::ByteStreams::new(
        tokio::io::stdout().compat_write(),
        tokio::io::stdin().compat(),
    )
}

/// Run a gissyphus CLI command. Returns the output as a string.
/// This is the entry point for both the binary and tests.
pub async fn run(args: &[&str]) -> anyhow::Result<String> {
    use clap::Parser;

    let full_args: Vec<&str> = std::iter::once("gissyphus")
        .chain(args.iter().copied())
        .collect();
    let cli = config::Cli::try_parse_from(full_args)?;
    let db_path = cli.db_path();

    let mut g = Gissyphus::open(&db_path, "https://api.github.com").await?;

    match &cli.command {
        Some(config::Command::Acp { mode }) => {
            use agent_client_protocol::ConnectTo;

            let gissyphus = Arc::new(Mutex::new(g));

            match mode {
                config::AcpMode::Proxy => {
                    let proxy = acp::GissyphusProxy::new(gissyphus);
                    proxy
                        .connect_to(stdio_byte_streams())
                        .await
                        .map_err(|e| anyhow::anyhow!("{e}"))?;
                    Ok(String::new())
                }
                config::AcpMode::Agent { trace, serve } => {
                    use agent_client_protocol_conductor::{
                        ConductorImpl, McpBridgeMode, ProxiesAndAgent,
                    };

                    let agent_config = config::FileConfig::load(&cli)?;
                    let agent: agent_client_protocol::DynConnectTo<agent_client_protocol::Client> =
                        match &agent_config {
                            config::AgentConfig::Registry { agent } => {
                                agent_client_protocol::DynConnectTo::new(acpr::Acpr::new(agent))
                            }
                            config::AgentConfig::Command { command } => {
                                let acp_agent: agent_client_protocol_tokio::AcpAgent =
                                    command.parse().map_err(|e| anyhow::anyhow!("{e}"))?;
                                agent_client_protocol::DynConnectTo::new(acp_agent)
                            }
                        };

                    let proxy = acp::GissyphusProxy::new(gissyphus);
                    let mut conductor = ConductorImpl::new_agent(
                        "gissyphus",
                        ProxiesAndAgent::new(agent).proxy(proxy),
                        McpBridgeMode::default(),
                    );

                    // Wire trace options
                    let _viewer_server = match (trace, serve) {
                        (Some(path), false) => {
                            conductor = conductor
                                .trace_to_path(path)
                                .map_err(|e| anyhow::anyhow!("failed to open trace file: {e}"))?;
                            None
                        }
                        (None, true) => {
                            let (handle, server) =
                                agent_client_protocol_trace_viewer::serve_memory(
                                    agent_client_protocol_trace_viewer::TraceViewerConfig::default(
                                    ),
                                )
                                .map_err(|e| anyhow::anyhow!("{e}"))?;
                            conductor = conductor.trace_to(TraceHandleWriter(handle));
                            Some(tokio::spawn(server))
                        }
                        (Some(path), true) => {
                            conductor = conductor
                                .trace_to_path(path)
                                .map_err(|e| anyhow::anyhow!("failed to open trace file: {e}"))?;
                            let server = agent_client_protocol_trace_viewer::serve_file(
                                path.clone(),
                                agent_client_protocol_trace_viewer::TraceViewerConfig::default(),
                            );
                            Some(tokio::spawn(server))
                        }
                        (None, false) => None,
                    };

                    conductor
                        .run(stdio_byte_streams())
                        .await
                        .map_err(|e| anyhow::anyhow!("{e}"))?;
                    Ok(String::new())
                }
            }
        }
        Some(config::Command::Mcp) => {
            use agent_client_protocol::{ConnectTo, role::mcp};

            let server = Gissyphus::build_mcp_server::<mcp::Client>(Arc::new(Mutex::new(g)), None);
            server
                .connect_to(stdio_byte_streams())
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(String::new())
        }
        Some(config::Command::Serve { port, debug }) => {
            let agent_config = config::FileConfig::load(&cli)?;
            serve::run(*port, agent_config, &db_path, *debug).await?;
            Ok(String::new())
        }
        Some(config::Command::Tool(tool_cmd)) => g.dispatch(tool_cmd).await,
        None => Ok("gissyphus: no subcommand specified".to_string()),
    }
}

fn format_item(t: &tools::ActivityItem) -> String {
    let num = t
        .subject_number
        .map(|n| format!("#{n}"))
        .unwrap_or_default();
    let unread = if t.unread_events > 0 {
        format!("●{}", t.unread_events)
    } else {
        " ".to_string()
    };
    let follow_up = if t.has_follow_up { " ⚑" } else { "" };
    let snoozed = if tools::is_snoozed(t.snoozed_until.as_deref()) {
        format!(" 💤→{}", t.snoozed_until.as_deref().unwrap_or(""))
    } else {
        String::new()
    };
    let status = t
        .subject_status
        .as_deref()
        .map(|s| format!(" ({s})"))
        .unwrap_or_default();
    let note = t
        .note_summary
        .as_deref()
        .map(|s| format!(" — {s}"))
        .unwrap_or_default();
    let summary = t
        .triage_summary
        .as_deref()
        .map(|s| format!(" [{s}]"))
        .unwrap_or_default();
    let labels = if t.labels.is_empty() {
        String::new()
    } else {
        format!(" {{{}}}", t.labels.join(", "))
    };
    format!(
        "{unread} {}/{num} {} [{}]{status}{follow_up}{snoozed}{labels}{summary}{note}\n",
        t.repo, t.subject_title, t.reason
    )
}
