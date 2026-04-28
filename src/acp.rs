use acpr::Acpr;
use agent_client_protocol::mcp_server::McpServer;
use agent_client_protocol::schema::{
    ContentBlock, ContentChunk, InitializeRequest, ProtocolVersion, RequestPermissionOutcome,
    RequestPermissionRequest, RequestPermissionResponse, SelectedPermissionOutcome,
    SessionNotification, SessionUpdate, TextContent,
};
use agent_client_protocol::util::MatchDispatch;
use agent_client_protocol::{
    ActiveSession, Agent, Client, ConnectionTo, DynConnectTo, SessionMessage,
};
use agent_client_protocol_conductor::{ConductorImpl, McpBridgeMode, ProxiesAndAgent};
use agent_client_protocol_tokio::AcpAgent;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tracing::{debug, info};

use crate::config::AgentConfig;

/// Screen update sent from the MCP tool handler to the TUI.
#[derive(Debug, Clone)]
pub struct ScreenUpdate {
    pub markdown: String,
    pub breadcrumbs: Vec<String>,
}

/// Messages from the ACP session task to the TUI.
#[derive(Debug)]
pub enum ChatMessage {
    /// Agent text chunk (streaming).
    Text(String),
    /// Agent turn completed.
    TurnDone,
    /// Session error — agent crashed or auth failed.
    Error(String),
}

#[derive(Debug, Deserialize, JsonSchema)]
struct ShowScreenInput {
    /// Markdown content to render in the TUI.
    markdown: String,
    /// Navigation breadcrumbs trail.
    #[serde(default)]
    breadcrumbs: Vec<String>,
}

#[derive(Debug, Serialize, JsonSchema)]
struct ShowScreenOutput {
    ok: bool,
}

const SYSTEM_PROMPT: &str = r#"You are Gissyphus, a GitHub notification assistant running inside a terminal UI.

You have a `show_screen` tool — call it with markdown content and breadcrumbs to update what the user sees.

Use `action:` links for navigation. For example:
```markdown
- [📬 View notifications](action:view-notifications)
- [🔍 Search](action:search)
```

When the user selects an action link, you'll receive it as `<action-url>NAME</action-url>`.
When the user types in the chat box, you'll receive their text directly.

Start by calling show_screen with a welcome screen."#;

/// Run the ACP session task. This is spawned on the tokio runtime.
pub async fn run_session(
    agent_config: AgentConfig,
    screen_tx: mpsc::UnboundedSender<ScreenUpdate>,
    mut prompt_rx: mpsc::UnboundedReceiver<String>,
    chat_tx: mpsc::UnboundedSender<ChatMessage>,
) -> anyhow::Result<()> {
    info!(agent = ?agent_config, "starting ACP session");

    let agent: DynConnectTo<Client> = match &agent_config {
        AgentConfig::Registry { agent } => DynConnectTo::new(Acpr::new(agent)),
        AgentConfig::Command { command } => {
            let acp_agent = command
                .parse::<AcpAgent>()
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            DynConnectTo::new(acp_agent)
        }
    };

    // Wrap the agent in a conductor so MCP servers are properly proxied
    let conductor = ConductorImpl::new_agent(
        "gissyphus",
        ProxiesAndAgent::new(agent),
        McpBridgeMode::default(),
    );

    let mcp = {
        let screen_tx = screen_tx.clone();
        McpServer::<Agent, _>::builder("gissyphus-tools".to_string())
            .instructions("Tools for controlling the Gissyphus TUI")
            .tool_fn(
                "show_screen",
                "Update the terminal UI with new markdown content and breadcrumbs",
                async move |input: ShowScreenInput, _cx| {
                    debug!(breadcrumbs = ?input.breadcrumbs, md_len = input.markdown.len(), "show_screen called");
                    let _ = screen_tx.send(ScreenUpdate {
                        markdown: input.markdown,
                        breadcrumbs: input.breadcrumbs,
                    });
                    Ok(ShowScreenOutput { ok: true })
                },
                agent_client_protocol::tool_fn!(),
            )
            .build()
    };

    Client
        .builder()
        .name("gissyphus")
        .on_receive_request(
            async move |request: RequestPermissionRequest, responder, _cx| {
                debug!("auto-approving permission request");
                let option_id = request.options.first().map(|opt| opt.option_id.clone());
                if let Some(id) = option_id {
                    responder.respond(RequestPermissionResponse::new(
                        RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(id)),
                    ))
                } else {
                    responder.respond(RequestPermissionResponse::new(
                        RequestPermissionOutcome::Cancelled,
                    ))
                }
            },
            agent_client_protocol::on_receive_request!(),
        )
        .connect_with(conductor, async |cx: ConnectionTo<Agent>| {
            info!("connected to conductor, initializing");
            cx.send_request(InitializeRequest::new(ProtocolVersion::V1))
                .block_task()
                .await?;

            info!("initialized, creating session");
            cx.build_session_cwd()?
                .with_mcp_server(mcp)?
                .block_task()
                .run_until(async |mut session| {
                    info!("session started, sending opening prompt");
                    session.send_prompt(format!(
                        "<system-prompt>\n{SYSTEM_PROMPT}\n</system-prompt>\n\nReview recent unread notifications."
                    ))?;

                    read_turn(&mut session, &chat_tx).await?;
                    info!("first turn complete");

                    while let Some(user_input) = prompt_rx.recv().await {
                        debug!(input = %user_input, "sending user prompt");
                        session.send_prompt(user_input)?;
                        read_turn(&mut session, &chat_tx).await?;
                    }

                    info!("prompt channel closed, session ending");
                    Ok(())
                })
                .await
        })
        .await?;

    Ok(())
}

/// Read a full agent turn, forwarding text chunks to the chat pane.
async fn read_turn(
    session: &mut ActiveSession<'_, Agent>,
    chat_tx: &mpsc::UnboundedSender<ChatMessage>,
) -> Result<(), agent_client_protocol::Error> {
    loop {
        let update = session.read_update().await?;
        match update {
            SessionMessage::SessionMessage(dispatch) => {
                MatchDispatch::new(dispatch)
                    .if_notification(
                        async |notif: SessionNotification| -> Result<(), agent_client_protocol::Error> {
                            if let SessionUpdate::AgentMessageChunk(ContentChunk {
                                content: ContentBlock::Text(TextContent { text, .. }),
                                ..
                            }) = notif.update
                            {
                                let _ = chat_tx.send(ChatMessage::Text(text));
                            }
                            Ok(())
                        },
                    )
                    .await
                    .otherwise_ignore()?;
            }
            SessionMessage::StopReason(_) => {
                let _ = chat_tx.send(ChatMessage::TurnDone);
                break;
            }
            _ => {}
        }
    }
    Ok(())
}
