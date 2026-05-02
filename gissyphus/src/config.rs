use std::path::PathBuf;

use clap::{Parser, Subcommand};
use serde::Deserialize;

#[derive(Parser)]
#[command(
    name = "gissyphus",
    about = "GitHub notification assistant powered by ACP",
    arg_required_else_help = true
)]
pub struct Cli {
    /// ACP agent from the registry (e.g. "claude-code")
    #[arg(long)]
    pub agent: Option<String>,

    /// Raw command to spawn as ACP agent (e.g. "kiro-cli acp")
    #[arg(long, name = "cmd")]
    pub agent_command: Option<String>,

    /// Path to config file
    #[arg(long)]
    pub config: Option<PathBuf>,

    /// Path to SQLite database file
    #[arg(long)]
    pub db: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Start ACP listener
    Acp {
        #[command(subcommand)]
        mode: AcpMode,
    },
    /// Run standalone MCP server over stdio
    Mcp,
    /// Start the web UI server
    Serve {
        /// Port to listen on
        #[arg(long, default_value_t = 3000)]
        port: u16,
        /// Enable debug logging in the browser console
        #[arg(long)]
        debug: bool,
    },
    /// MCP-dispatchable tool commands (also available as CLI subcommands)
    #[command(flatten)]
    Tool(ToolCommand),
}

#[derive(Subcommand)]
pub enum AcpMode {
    /// Run as ACP proxy (external conductor manages the agent)
    Proxy,
    /// Run as ACP agent (self-contained: conductor + proxy + LLM agent)
    Agent {
        /// Path to write trace events (newline-delimited JSON for sequence diagram viewer)
        #[arg(long)]
        trace: Option<std::path::PathBuf>,

        /// Serve trace viewer in browser with live updates
        #[arg(long)]
        serve: bool,
    },
}

/// Commands that map 1:1 to MCP tools. Both the CLI subcommands and
/// the MCP tool handlers go through these.
#[derive(Subcommand, Debug)]
pub enum ToolCommand {
    /// List active threads (query_activity)
    Ls {
        scope: Option<String>,
        /// Only threads updated after this time (RFC 3339)
        #[arg(long)]
        since: Option<String>,
        /// Only threads with unread events
        #[arg(long)]
        unread: bool,
        /// Only threads marked for follow-up
        #[arg(long)]
        follow_up: bool,
        /// Filter by subject status (open, closed, merged)
        #[arg(long)]
        status: Option<String>,
        /// Filter by label name
        #[arg(long)]
        label: Option<String>,
        /// Filter by notification reason
        #[arg(long)]
        reason: Option<String>,
        /// Show only the Notifications section
        #[arg(long)]
        notifications: bool,
        /// Show only a specific queue section (by saved search name)
        #[arg(long)]
        section: Option<String>,
    },
    /// Show thread detail
    Show { scope: String },
    /// Save a note at a scope
    Note {
        scope: String,
        summary: String,
        details: Option<String>,
    },
    /// List notes (all or at a specific scope)
    Notes {
        scope: Option<String>,
        /// Also return notes at all ancestor scopes
        #[arg(long)]
        with_parents: bool,
    },
    /// Delete a note at a scope
    DeleteNote { scope: String },
    /// Show activity log
    Log {
        /// Only entries after this time (RFC 3339)
        #[arg(long)]
        since: Option<String>,
        /// Maximum entries to return
        #[arg(long, default_value_t = 50)]
        limit: usize,
    },
    /// Clear cached events for a thread (forces re-fetch)
    ClearCache { scope: String },
    /// Mark a thread as read (set read_up_to to latest event ID)
    MarkRead { scope: String },
    /// Mark a thread for follow-up
    SetFollowUp { scope: String },
    /// Clear follow-up marker
    ClearFollowUp { scope: String },
    /// Set per-thread triage summary
    SetSummary { scope: String, text: String },
    /// Snooze a thread until a given time (RFC 3339 or relative like "2h", "tomorrow")
    Snooze { scope: String, until: String },
    /// Remove snooze from a thread
    Unsnooze { scope: String },
    /// Show verbatim content from a GitHub URL
    ShowContent { url: String },
    /// Sync GitHub notifications into the database
    Sync,
    /// Show items blocked on me (assignments + review requests)
    Queue {
        /// Filter by reason
        #[arg(long)]
        reason: Option<String>,
    },
    /// Add an item to the queue (agent-managed, persists until removed)
    QueueAdd { scope: String, reason: String },
    /// Dismiss a queue item (hidden, won't be re-added automatically)
    QueueDismiss { scope: String },
    /// Hard-remove a queue item (all reasons)
    QueueRemove { scope: String },
    /// Dump full database as JSON
    Dump,
    /// Add a saved search to the queue
    QueueSearchAdd { name: String, query: String },
    /// List saved searches
    QueueSearchList,
    /// Remove a saved search
    QueueSearchRemove { name: String },
}

impl Cli {
    /// Resolve the database path: --db flag, or default location.
    pub fn db_path(&self) -> PathBuf {
        self.db.clone().unwrap_or_else(|| {
            dirs::data_local_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("gissyphus")
                .join("gissyphus.db")
        })
    }
}

/// How to launch the agent.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum AgentConfig {
    Registry { agent: String },
    Command { command: String },
}

impl Default for AgentConfig {
    fn default() -> Self {
        AgentConfig::Registry {
            agent: "claude-code".to_string(),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct FileConfig {
    pub agent: Option<String>,
    pub command: Option<String>,
}

impl FileConfig {
    pub fn load(cli: &Cli) -> anyhow::Result<AgentConfig> {
        let path = cli.config.clone().unwrap_or_else(|| {
            if let Some(home) = dirs::home_dir() {
                let xdg = home.join(".config").join("gissyphus").join("config.toml");
                if xdg.exists() {
                    return xdg;
                }
            }
            dirs::config_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join("gissyphus")
                .join("config.toml")
        });

        let file_config = if path.exists() {
            let contents = std::fs::read_to_string(&path)?;
            toml::from_str::<FileConfig>(&contents)?
        } else {
            FileConfig::default()
        };

        let command = cli.agent_command.as_ref().or(file_config.command.as_ref());
        let agent = cli.agent.as_ref().or(file_config.agent.as_ref());

        if let Some(cmd) = command {
            Ok(AgentConfig::Command {
                command: cmd.clone(),
            })
        } else if let Some(name) = agent {
            Ok(AgentConfig::Registry {
                agent: name.clone(),
            })
        } else {
            Ok(AgentConfig::default())
        }
    }
}
