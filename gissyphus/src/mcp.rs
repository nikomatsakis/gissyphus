use std::sync::Arc;

use agent_client_protocol::mcp_server::McpServer;
use agent_client_protocol::{Role, RunWithConnectionTo};
use clap::Subcommand;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use crate::Gissyphus;

#[derive(Debug, Deserialize, JsonSchema)]
struct GissyphusParams {
    /// CLI arguments (e.g. ["ls", "github:rust-lang"])
    args: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
struct GissyphusOutput {
    output: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ShowContentParams {
    /// GitHub URL (e.g. "https://github.com/owner/repo/issues/123#issuecomment-456")
    url: String,
}

#[derive(Debug, Serialize, JsonSchema)]
struct ShowContentOutput {
    message: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ClearDisplayParams {}

#[derive(Debug, Serialize, JsonSchema)]
struct ClearDisplayOutput {
    message: String,
}

/// Messages sent from MCP tools to the proxy for display in the content pane.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type")]
pub enum DisplayMessage {
    #[serde(rename = "present-content")]
    PresentContent {
        url: String,
        author: String,
        content_type: String,
        body: String,
        scope: String,
    },
    #[serde(rename = "clear-display")]
    ClearDisplay,
}

pub type DisplaySender = Option<tokio::sync::mpsc::Sender<DisplayMessage>>;

/// Derive a gissyphus scope from a GitHub URL.
/// e.g. "https://github.com/owner/repo/issues/123#issuecomment-456" → "github:owner/repo#123"
fn url_to_scope(url: &str) -> String {
    let path = url
        .trim_start_matches("https://github.com/")
        .trim_start_matches("http://github.com/")
        .split('#')
        .next()
        .unwrap_or("");
    let parts: Vec<&str> = path.split('/').collect();
    match parts.as_slice() {
        [owner, repo, _, number, ..] => {
            format!("github:{owner}/{repo}#{number}")
        }
        [owner, repo, ..] => format!("github:{owner}/{repo}"),
        _ => format!("github:{path}"),
    }
}

fn tool_description() -> String {
    let mut buf = Vec::new();
    crate::config::ToolCommand::augment_subcommands(clap::Command::new("gissyphus"))
        .write_help(&mut buf)
        .ok();
    String::from_utf8(buf).unwrap_or_else(|_| "gissyphus CLI tool".to_string())
}

pub fn build_mcp_server<R: Role>(
    gissyphus: Arc<Mutex<Gissyphus>>,
    display_tx: DisplaySender,
) -> McpServer<R, impl RunWithConnectionTo<R>> {
    let display_tx = Arc::new(Mutex::new(display_tx));

    McpServer::builder("gissyphus-tools")
        .instructions("GitHub activity assistant — use the gissyphus tool to query notifications, manage notes, and track activity. Use present-content to display GitHub content to the user in the content pane. Use clear-display to reset the content pane.")
        .tool_fn_mut(
            "gissyphus",
            tool_description(),
            {
                let gissyphus = gissyphus.clone();
                async move |params: GissyphusParams, _cx| {
                    use clap::Parser;
                    let mut full_args = vec!["gissyphus".to_string()];
                    full_args.extend(params.args);
                    let full_refs: Vec<&str> = full_args.iter().map(|s| s.as_str()).collect();

                    let tool_cmd = match crate::config::Cli::try_parse_from(&full_refs) {
                        Ok(cli) => match cli.command {
                            Some(crate::config::Command::Tool(cmd)) => cmd,
                            _ => {
                                return Err(agent_client_protocol::util::internal_error(
                                    "only tool subcommands are available via MCP",
                                ))
                            }
                        },
                        Err(e) => {
                            return Ok(GissyphusOutput {
                                output: e.to_string(),
                            });
                        }
                    };

                    let mut g = gissyphus.lock().await;
                    match g.dispatch(&tool_cmd).await {
                        Ok(output) => Ok(GissyphusOutput { output }),
                        Err(e) => Ok(GissyphusOutput {
                            output: format!("Error: {e}"),
                        }),
                    }
                }
            },
            agent_client_protocol::tool_fn_mut!(),
        )
        .tool_fn_mut(
            "present-content",
            "Fetch GitHub content and display it in the user's content pane. \
             You will NOT see the content — only a confirmation. Do not re-fetch or summarize. \
             Supports: issue/PR comments (URL#issuecomment-ID), review comments (URL#discussion_rID), \
             reviews (URL#pullrequestreview-ID), issue/PR body (URL).",
            {
                let gissyphus = gissyphus.clone();
                let display_tx = display_tx.clone();
                async move |params: ShowContentParams, _cx| {
                    let g = gissyphus.lock().await;
                    let base_url = &g.github_base_url;
                    match crate::github::fetch_content_by_url(base_url, &params.url).await {
                        Ok(content) => {
                            let author = content.author.as_deref().unwrap_or("unknown").to_string();
                            let tx = display_tx.lock().await;
                            if let Some(tx) = tx.as_ref() {
                                // Derive scope from GitHub URL: github:owner/repo#number
                                let scope = url_to_scope(&params.url);
                                let _ = tx
                                    .send(DisplayMessage::PresentContent {
                                        url: params.url,
                                        author: author.clone(),
                                        content_type: content.content_type.clone(),
                                        body: content.body,
                                        scope,
                                    })
                                    .await;
                                Ok(ShowContentOutput {
                                    message: format!(
                                        "Displayed to user: {} by @{author}. Do not repeat or summarize.",
                                        content.content_type
                                    ),
                                })
                            } else {
                                Ok(ShowContentOutput {
                                    message: format!(
                                        "## {} by @{author}\n\n{}",
                                        content.content_type, content.body
                                    ),
                                })
                            }
                        }
                        Err(e) => Ok(ShowContentOutput {
                            message: format!("Error fetching content: {e}"),
                        }),
                    }
                }
            },
            agent_client_protocol::tool_fn_mut!(),
        )
        .tool_fn_mut(
            "clear-display",
            "Clear the user's content pane. Use before presenting a new set of content, \
             e.g. when switching to a different thread or starting a new triage review.",
            {
                let display_tx = display_tx.clone();
                async move |_params: ClearDisplayParams, _cx| {
                    let tx = display_tx.lock().await;
                    if let Some(tx) = tx.as_ref() {
                        let _ = tx.send(DisplayMessage::ClearDisplay).await;
                    }
                    Ok(ClearDisplayOutput {
                        message: "Content pane cleared.".to_string(),
                    })
                }
            },
            agent_client_protocol::tool_fn_mut!(),
        )
        .build()
}
