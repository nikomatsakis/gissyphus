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
    /// Acknowledgment or content (if no streaming channel available)
    message: String,
}

/// Optional channel for streaming content to the user in ACP mode.
/// When None, show-content returns content directly in the tool result.
pub type ContentSender = Option<tokio::sync::mpsc::Sender<String>>;

fn tool_description() -> String {
    let mut buf = Vec::new();
    crate::config::ToolCommand::augment_subcommands(clap::Command::new("gissyphus"))
        .write_help(&mut buf)
        .ok();
    String::from_utf8(buf).unwrap_or_else(|_| "gissyphus CLI tool".to_string())
}

/// Build an MCP server. Pass `None` for standalone, `Some(tx)` for ACP streaming.
pub fn build_mcp_server<R: Role>(
    gissyphus: Arc<Mutex<Gissyphus>>,
    content_tx: ContentSender,
) -> McpServer<R, impl RunWithConnectionTo<R>> {
    let content_tx = Arc::new(Mutex::new(content_tx));

    McpServer::builder("gissyphus-tools")
        .instructions("GitHub activity assistant — use the gissyphus tool to query notifications, manage notes, and track activity. Use show-content to display verbatim GitHub content to the user.")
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
            "Fetch GitHub content and display it directly to the human. \
             The content is streamed to the user's screen — you will NOT see it in the tool result. \
             You only receive a confirmation that it was displayed. Do not re-fetch or re-summarize. \
             Supports: issue/PR comments (URL#issuecomment-ID), review comments (URL#discussion_rID), \
             reviews (URL#pullrequestreview-ID), issue/PR body (URL).",
            {
                let gissyphus = gissyphus.clone();
                async move |params: ShowContentParams, _cx| {
                    let g = gissyphus.lock().await;
                    let base_url = &g.github_base_url;
                    match crate::github::fetch_content_by_url(base_url, &params.url).await {
                        Ok(content) => {
                            let author = content.author.as_deref().unwrap_or("unknown");
                            let text = format!(
                                "---\n### [{} by @{author}]({})\n\n{}\n---",
                                content.content_type, params.url, content.body
                            );

                            // If we have a streaming channel, send through it
                            let tx = content_tx.lock().await;
                            if let Some(tx) = tx.as_ref() {
                                let _ = tx.send(text).await;
                                Ok(ShowContentOutput {
                                    message: format!(
                                        "Content displayed to user: {} by @{author}. The human can see it — do not repeat or summarize it.",
                                        content.content_type
                                    ),
                                })
                            } else {
                                // No channel — return content directly
                                Ok(ShowContentOutput { message: text })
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
        .build()
}
