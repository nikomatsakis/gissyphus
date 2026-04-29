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

fn tool_description() -> String {
    let mut buf = Vec::new();
    crate::config::ToolCommand::augment_subcommands(clap::Command::new("gissyphus"))
        .write_help(&mut buf)
        .ok();
    String::from_utf8(buf).unwrap_or_else(|_| "gissyphus CLI tool".to_string())
}

pub fn build_mcp_server<R: Role>(
    gissyphus: Arc<Mutex<Gissyphus>>,
) -> McpServer<R, impl RunWithConnectionTo<R>> {
    McpServer::builder("gissyphus-tools")
        .instructions("GitHub activity assistant — use the gissyphus tool to query notifications, manage notes, and track activity")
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
        .build()
}
