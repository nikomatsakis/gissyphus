use std::collections::HashSet;
use std::sync::Arc;

use agent_client_protocol::UntypedMessage;
use agent_client_protocol::schema::{
    NewSessionRequest, PromptRequest, PromptResponse, RequestPermissionOutcome,
    RequestPermissionRequest, RequestPermissionResponse, SelectedPermissionOutcome, SessionId,
    StopReason, ToolKind,
};
use agent_client_protocol::{Agent, Client, Conductor, ConnectTo, Proxy};
use tokio::sync::{Mutex, Notify};
use tracing::info;

use crate::Gissyphus;

const SYSTEM_PROMPT: &str = r#"You are Gissyphus, a GitHub activity assistant.

You have a tool called `gissyphus` that accepts CLI-style arguments.
Use it to query GitHub notifications, manage notes, and track triage state.

## Triage workflow

1. Start with `gissyphus ls` to see all threads. Use filter flags to focus:
   - `ls --unread` — threads with new activity
   - `ls --follow-up` — threads you marked for action
   - `ls --status open` — only open issues/PRs
   - `ls --reason review_requested` — review requests
   - `ls --label bug` — threads with a specific label
   Flags combine with AND. Scope prefix filters by org/repo/thread.

   Use `gissyphus queue` to see the user's curated attention list.
   The queue surfaces things the user should care about. Items appear
   automatically from notifications and saved searches (marked auto),
   and you can also add items manually. Use it to track things the
   user is monitoring or interested in.

   - `queue-add <scope> <reason>` — manually add (persists until removed)
   - `queue-dismiss <scope>` — hide an item (won't be re-added by auto sync)
   - `queue-remove <scope>` — hard delete

   Auto-managed items are removed when their source no longer returns
   them (e.g. unassigned, PR merged). Dismissed items stay hidden even
   if the search still returns them — unless manually re-added.

   Use `ls --section <name>` to show only one queue section, or
   `ls --notifications` for just notifications.

6. Manage queue searches with:
   - `queue-search-list` — show current saved searches
   - `queue-search-add <name> <github-search-query>` — add a new search
   - `queue-search-remove <name>` — remove a search
   The queue is populated during sync from these saved searches.
   Default searches: `assigned` (assignee:@me is:open) and
   `review_requested` (review-requested:@me is:open). Add more
   based on what the user cares about (e.g. FCP items, PRs in
   specific orgs).

2. Drill into a thread with `gissyphus show <scope>`.
   The output includes comment URLs you can pass to show-content.

3. To see exact comment text, use `present-content` with a GitHub URL.
   This tool displays content **directly to the human** in a separate
   content pane — you will NOT see the content in the tool result, only
   a confirmation. Do not re-fetch, repeat, or summarize what was presented.
   **Default behavior: present full content.** Unless the user explicitly
   asks for a summary, always use present-content to display comments
   verbatim. The show command output includes clickable URLs for each
   comment — pass those directly to present-content.

   Use `clear-display` to reset the content pane before presenting a new
   set of content (e.g. switching threads or starting a new triage review).
   Always clear before showing content for a different thread.

4. After reviewing, update triage state:
   - `mark-read <scope>` — mark all current events as read
   - `set-follow-up <scope>` — flag for user action needed
   - `clear-follow-up <scope>` — clear the flag
   - `set-summary <scope> <text>` — one-liner triage status
     (e.g. "waiting on review", "merged, no action needed")
   - `snooze <scope> <time>` — hide until a time (RFC 3339).
     Use when the user says "I'll look at this later" or "after lunch".
     Convert relative times to absolute RFC 3339 timestamps.
   - `unsnooze <scope>` — remove snooze

5. Use `note` for persistent rules at any scope level:
   - `note global "release-plz PRs are low priority"`
   - `note github:rust-lang "this org uses squash merges"`
   Notes are durable context. Summaries change often during triage.

## Checking context

Before triaging a thread, check notes at all ancestor scopes:
- `notes github:owner/repo#N` (thread)
- `notes github:owner/repo` (repo)
- `notes github:owner` (org)
- `notes global`

## Heuristics

- Merged PR + no unread events = low priority (already done)
- `review_requested` reason = high priority
- Draft PRs = low priority unless explicitly followed up
- Threads with follow-up flag = user is waiting on something

## Notification reasons

Valid values for `--reason`: assign, author, comment, ci_activity,
invitation, manual, mention, review_requested, security_alert,
state_change, subscribed, team_mention.

## Scopes

Hierarchical: `global`, `github:org`, `github:org/repo`, `github:org/repo#number`.

## Scope selection from the UI

When the user selects a scope in the overview panel, you receive a message like:

```
<scope-selection>
  <scope>github:rust-lang/rust#123</scope>
</scope-selection>
```

When you receive this:
1. Use `clear-display` to reset the content pane.
2. Check notes at the selected scope and its ancestors.
3. If it's a specific thread: use `show` then `present-content` to display
   the thread details and recent comments. Always begin your reply with
   a one-line summary that includes the current subject status
   (e.g. "PR #123 is **merged**" or "Issue #456 is **closed**").
   Surface merged/closed state up-front — it changes the priority.
4. If it's an org or repo: summarize the notable threads in that scope
   using `ls` with the scope prefix, and present key items.
5. Present any existing notes/summaries you have for context.

## Mark as read from the UI

When the user clicks "Mark as read" on a content card, you receive:

```
<mark-as-read>
  <scope>github:rust-lang/rust#123</scope>
</mark-as-read>
```

When you receive this:
1. Run `mark-read <scope>` to mark the thread as read.
2. Pick the next likely thread of interest (e.g. next unread, next in
   the same repo, or next queue item) and present it automatically
   using `clear-display` then `show` + `present-content`."#;

/// Tracks sessions where the initial prompt is still running.
/// User prompts are held until the initial prompt completes.
#[derive(Clone)]
struct PendingInit {
    pending: Arc<std::sync::Mutex<HashSet<SessionId>>>,
    notify: Arc<Notify>,
}

impl PendingInit {
    fn new() -> Self {
        Self {
            pending: Arc::new(std::sync::Mutex::new(HashSet::new())),
            notify: Arc::new(Notify::new()),
        }
    }

    fn mark_pending(&self, session_id: SessionId) {
        self.pending.lock().unwrap().insert(session_id);
    }

    fn signal_completed(&self, session_id: &SessionId) {
        self.pending.lock().unwrap().remove(session_id);
        self.notify.notify_waiters();
    }

    async fn await_completion(&self, session_id: &SessionId) {
        loop {
            let notified = self.notify.notified();
            if !self.pending.lock().unwrap().contains(session_id) {
                return;
            }
            notified.await;
        }
    }
}

/// Gissyphus ACP proxy component. Provides MCP tools and sends an initial prompt on session start.
pub struct GissyphusProxy {
    gissyphus: Arc<Mutex<Gissyphus>>,
}

impl GissyphusProxy {
    pub fn new(gissyphus: Arc<Mutex<Gissyphus>>) -> Self {
        Self { gissyphus }
    }
}

impl ConnectTo<Conductor> for GissyphusProxy {
    async fn connect_to(
        self,
        client: impl ConnectTo<Proxy>,
    ) -> Result<(), agent_client_protocol::Error> {
        let gissyphus = self.gissyphus;
        let pending = PendingInit::new();

        Proxy
            .builder()
            .name("gissyphus-proxy")
            // Handle new sessions: register MCP server, send initial prompt
            .on_receive_request_from(
                Client,
                {
                    let gissyphus = gissyphus.clone();
                    let pending = pending.clone();
                    async move |req: NewSessionRequest, responder, cx| {
                        let gissyphus = gissyphus.clone();
                        let pending = pending.clone();

                        // Create channel for display notifications
                        let (display_tx, mut display_rx) =
                            tokio::sync::mpsc::channel::<crate::mcp::DisplayMessage>(16);

                        let mcp = Gissyphus::build_mcp_server::<Conductor>(
                            gissyphus.clone(),
                            Some(display_tx),
                        );
                        cx.build_session_from(req)
                            .with_mcp_server(mcp)?
                            .on_proxy_session_start(responder, async move |session_id| {
                                // Spawn task to forward display messages as custom notifications
                                cx.spawn({
                                    let cx = cx.clone();
                                    async move {
                                        while let Some(msg) = display_rx.recv().await {
                                            let method = match &msg {
                                                crate::mcp::DisplayMessage::PresentContent {
                                                    ..
                                                } => "_gissyphus/present-content",
                                                crate::mcp::DisplayMessage::ClearDisplay => {
                                                    "_gissyphus/clear-display"
                                                }
                                            };
                                            if let Ok(notification) =
                                                UntypedMessage::new(method, &msg)
                                            {
                                                cx.send_notification_to(Client, notification)?;
                                            }
                                        }
                                        Ok(())
                                    }
                                })?;
                                info!(?session_id, "session started, syncing notifications");
                                {
                                    let mut g = gissyphus.lock().await;
                                    if let Err(e) = g.sync_once(|_| {}).await {
                                        tracing::warn!(?e, "sync failed, continuing anyway");
                                    }
                                }

                                info!(?session_id, "sending initial prompt");
                                pending.mark_pending(session_id.clone());

                                let prompt = format!(
                                    "<system-prompt>\n{SYSTEM_PROMPT}\n</system-prompt>\n\n\
                                     Review recent unread notifications."
                                );
                                let sid = session_id.clone();
                                cx.send_request_to(
                                    Agent,
                                    PromptRequest::new(session_id, vec![prompt.into()]),
                                )
                                .on_receiving_result({
                                    let pending = pending.clone();
                                    async move |result| {
                                        match &result {
                                            Ok(PromptResponse {
                                                stop_reason: StopReason::EndTurn,
                                                ..
                                            }) => info!(?sid, "initial prompt completed"),
                                            Ok(PromptResponse { stop_reason, .. }) => info!(
                                                ?sid,
                                                ?stop_reason,
                                                "initial prompt ended abnormally"
                                            ),
                                            Err(err) => {
                                                tracing::error!(?sid, ?err, "initial prompt failed")
                                            }
                                        }
                                        pending.signal_completed(&sid);
                                        result.map(|_| ())
                                    }
                                })
                            })
                    }
                },
                agent_client_protocol::on_receive_request!(),
            )
            // Auto-approve permission requests for gissyphus tools and non-destructive actions
            .on_receive_request_from(
                Agent,
                async move |req: RequestPermissionRequest, responder, cx| {
                    let title = req.tool_call.fields.title.as_deref().unwrap_or("");
                    let kind = req.tool_call.fields.kind.as_ref();
                    let auto = title.contains("@gissyphus-tools/")
                        || matches!(
                            kind,
                            Some(
                                ToolKind::Read
                                    | ToolKind::Search
                                    | ToolKind::Think
                                    | ToolKind::Fetch
                            )
                        );
                    if auto {
                        if let Some(opt) = req.options.first() {
                            info!(title, "auto-approving permission");
                            responder.respond(RequestPermissionResponse::new(
                                RequestPermissionOutcome::Selected(SelectedPermissionOutcome::new(
                                    opt.option_id.clone(),
                                )),
                            ))
                        } else {
                            cx.send_request_to(Client, req)
                                .forward_response_to(responder)
                        }
                    } else {
                        cx.send_request_to(Client, req)
                            .forward_response_to(responder)
                    }
                },
                agent_client_protocol::on_receive_request!(),
            )
            // Hold user prompts until initial prompt completes
            .on_receive_request_from(
                Client,
                {
                    let pending = pending.clone();
                    async move |req: PromptRequest, responder, cx| {
                        let session_id = req.session_id.clone();
                        pending.await_completion(&session_id).await;
                        cx.send_request_to(Agent, req)
                            .forward_response_to(responder)
                    }
                },
                agent_client_protocol::on_receive_request!(),
            )
            .connect_to(client)
            .await
    }
}
