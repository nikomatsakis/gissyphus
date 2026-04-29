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
use tracing::{debug, info};

use gissyphus::config::AgentConfig;

/// Messages from the ACP session.
#[derive(Debug)]
pub enum ChatMessage {
    Text(String),
    TurnDone,
    Error(String),
}

const SYSTEM_PROMPT: &str = r#"You are Gissyphus, a GitHub activity assistant.

You have tools to query GitHub activity and maintain notes.
When the user asks "what's new", call `query_activity` and summarize the results.
When saving a note, always include a one-liner summary and detailed context.
Use scopes hierarchically: `global`, `github:org`, `github:org/repo`, `github:org/repo#number`."#;

/// Run the ACP proxy session. Spawns the underlying agent, registers MCP tools,
/// and proxies conversation over stdio.
pub async fn run_session(agent_config: AgentConfig) -> anyhow::Result<()> {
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

    let conductor = ConductorImpl::new_agent(
        "gissyphus",
        ProxiesAndAgent::new(agent),
        McpBridgeMode::default(),
    );

    // MCP tools will be registered here in step 1c.
    let mcp = McpServer::<Agent, _>::builder("gissyphus-tools".to_string())
        .instructions("Tools for Gissyphus GitHub activity assistant")
        .build();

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

                    read_turn(&mut session).await?;
                    info!("session complete");
                    Ok(())
                })
                .await
        })
        .await?;

    Ok(())
}

/// Read a full agent turn, logging text chunks.
async fn read_turn(
    session: &mut ActiveSession<'_, Agent>,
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
                                debug!(text_len = text.len(), "agent text chunk");
                            }
                            Ok(())
                        },
                    )
                    .await
                    .otherwise_ignore()?;
            }
            SessionMessage::StopReason(_) => break,
            _ => {}
        }
    }
    Ok(())
}
