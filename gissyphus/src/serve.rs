use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use axum::extract::Query;
use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{Message, WebSocket};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use rust_embed::Embed;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::Mutex;
use tokio_util::compat::{TokioAsyncReadCompatExt, TokioAsyncWriteCompatExt};

use crate::Gissyphus;
use crate::acp;
use crate::config;

#[derive(Embed)]
#[folder = "$CARGO_MANIFEST_DIR/../web/dist"]
struct Assets;

async fn static_handler(
    axum::extract::State(state): axum::extract::State<AppState>,
    uri: axum::http::Uri,
) -> Response {
    let path = uri.path().trim_start_matches('/');
    let path = if path.is_empty() || !path.contains('.') {
        "index.html"
    } else {
        path
    };

    match Assets::get(path) {
        Some(file) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            let body = if (path == "index.html" || path == "chat.html" || path == "overview.html")
                && state.debug
            {
                // Inject debug flag before closing </head>
                let html = String::from_utf8_lossy(&file.data);
                let injected = html.replace(
                    "</head>",
                    "<script>window.GISSYPHUS_DEBUG=true;</script></head>",
                );
                Body::from(injected)
            } else {
                Body::from(file.data.to_vec())
            };
            Response::builder()
                .header(
                    header::CONTENT_TYPE,
                    HeaderValue::from_str(mime.as_ref()).unwrap(),
                )
                .body(body)
                .unwrap()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Clone)]
struct AppState {
    agent_config: config::AgentConfig,
    db_path: std::path::PathBuf,
    debug: bool,
    db_changed_tx: tokio::sync::broadcast::Sender<()>,
}

async fn ws_handler(
    ws: WebSocketUpgrade,
    axum::extract::State(state): axum::extract::State<AppState>,
) -> Response {
    ws.on_upgrade(move |socket| handle_ws(socket, state))
}

#[derive(serde::Deserialize)]
struct ThreadsQuery {
    scope: Option<String>,
}

async fn threads_handler(
    axum::extract::State(state): axum::extract::State<AppState>,
    Query(query): Query<ThreadsQuery>,
) -> Response {
    let g = match Gissyphus::open(&state.db_path, "https://api.github.com").await {
        Ok(g) => g,
        Err(e) => {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
    };
    let mut g = g;
    match g.query_api(query.scope.as_deref()).await {
        Ok((items, notes)) => {
            let notes_json: Vec<serde_json::Value> = notes
                .into_iter()
                .map(|(scope, summary, details)| {
                    serde_json::json!({ "scope": scope, "summary": summary, "details": details })
                })
                .collect();
            Json(serde_json::json!({ "threads": items, "notes": notes_json })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

async fn events_handler(
    axum::extract::State(state): axum::extract::State<AppState>,
) -> axum::response::sse::Sse<
    impl futures_util::Stream<
        Item = Result<axum::response::sse::Event, std::convert::Infallible>,
    >,
> {
    use axum::response::sse::{Event, KeepAlive, Sse};

    let mut rx = state.db_changed_tx.subscribe();
    let stream = async_stream::stream! {
        loop {
            match rx.recv().await {
                Ok(()) => yield Ok::<_, std::convert::Infallible>(Event::default().data("changed")),
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    };
    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("keep-alive"),
    )
}

async fn handle_ws(socket: WebSocket, state: AppState) {
    use agent_client_protocol_conductor::{ConductorImpl, McpBridgeMode, ProxiesAndAgent};

    tracing::info!("WebSocket connected, setting up conductor");

    // Build the agent connector
    let agent: agent_client_protocol::DynConnectTo<agent_client_protocol::Client> =
        match &state.agent_config {
            config::AgentConfig::Registry { agent } => {
                agent_client_protocol::DynConnectTo::new(acpr::Acpr::new(agent))
            }
            config::AgentConfig::Command { command } => {
                let acp_agent: agent_client_protocol_tokio::AcpAgent = match command.parse() {
                    Ok(a) => a,
                    Err(e) => {
                        tracing::error!("bad agent command: {e}");
                        return;
                    }
                };
                agent_client_protocol::DynConnectTo::new(acp_agent)
            }
        };

    // Open gissyphus DB + proxy
    let g = match Gissyphus::open(&state.db_path, "https://api.github.com").await {
        Ok(g) => g,
        Err(e) => {
            tracing::error!("failed to open db: {e}");
            return;
        }
    };
    let mut g = g;
    g.set_change_notifier(state.db_changed_tx.clone());
    let gissyphus = Arc::new(Mutex::new(g));
    let proxy = acp::GissyphusProxy::new(gissyphus);

    // Build conductor
    let conductor = ConductorImpl::new_agent(
        "gissyphus",
        ProxiesAndAgent::new(agent).proxy(proxy),
        McpBridgeMode::default(),
    );

    // Create in-memory pipe: conductor <-> WebSocket bridge
    // conductor writes to conductor_writer, we read from ws_reader
    // we write to ws_writer, conductor reads from conductor_reader
    let (conductor_reader, ws_writer) = tokio::io::duplex(64 * 1024);
    let (ws_reader, conductor_writer) = tokio::io::duplex(64 * 1024);

    let byte_streams = agent_client_protocol::ByteStreams::new(
        conductor_writer.compat_write(),
        conductor_reader.compat(),
    );

    let (mut ws_sink, mut ws_stream) = socket.split();

    // Task: WS messages → conductor (ndjson lines into ws_writer)
    let ws_to_conductor = tokio::spawn(async move {
        let mut writer = ws_writer;
        while let Some(Ok(msg)) = ws_stream.next().await {
            match msg {
                Message::Text(text) => {
                    tracing::debug!("WS→conductor: {}", &text[..text.len().min(120)]);
                    if writer.write_all(text.as_bytes()).await.is_err() {
                        break;
                    }
                    if writer.write_all(b"\n").await.is_err() {
                        break;
                    }
                    let _ = writer.flush().await;
                }
                Message::Close(_) => break,
                _ => {}
            }
        }
        tracing::info!("WS→conductor task ended");
    });

    // Task: conductor → WS (ndjson lines from ws_reader → WS text messages)
    let conductor_to_ws = tokio::spawn(async move {
        let mut lines = BufReader::new(ws_reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            if !line.is_empty() {
                tracing::debug!("conductor→WS: {}", &line[..line.len().min(120)]);
                if ws_sink.send(Message::Text(line.into())).await.is_err() {
                    break;
                }
            }
        }
        tracing::info!("conductor→WS task ended");
    });

    // Run the conductor on the pipe (blocks until connection closes)
    tracing::info!("starting conductor");
    if let Err(e) = conductor.run(byte_streams).await {
        tracing::error!("conductor error: {e}");
    }
    tracing::info!("conductor finished");

    ws_to_conductor.abort();
    conductor_to_ws.abort();
}

pub async fn run(
    port: u16,
    agent_config: config::AgentConfig,
    db_path: &Path,
    debug: bool,
) -> anyhow::Result<()> {
    let (db_changed_tx, _) = tokio::sync::broadcast::channel::<()>(16);
    let state = AppState {
        agent_config,
        db_path: db_path.to_path_buf(),
        debug,
        db_changed_tx,
    };

    let app = axum::Router::new()
        .route("/ws", get(ws_handler))
        .route("/api/threads", get(threads_handler))
        .route("/api/events", get(events_handler))
        .fallback(get(static_handler))
        .with_state(state);

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!("serving on http://{addr}");
    eprintln!("Gissyphus UI → http://{addr}");

    axum::serve(listener, app).await?;
    Ok(())
}
