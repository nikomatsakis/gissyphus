// Chat iframe entry point — mynah-ui + ACP via postMessage bridge to parent
import MynahUIExports from "@aws/mynah-ui";
const { MynahUI, ChatItemType } = MynahUIExports;
import { ClientSideConnection, PROTOCOL_VERSION, } from "@agentclientprotocol/sdk";
const DEBUG = window.GISSYPHUS_DEBUG === true || import.meta.env.DEV;
function dbg(...args) {
    if (DEBUG)
        console.log("[chat]", ...args);
}
function dbgWarn(...args) {
    if (DEBUG)
        console.warn("[chat]", ...args);
}
const TAB_ID = "main";
// --- State ---
let connection = null;
let sessionId = null;
let promptPending = false;
let streamingBody = "";
let currentMessageId = null;
let currentStreamType = null;
const toolCalls = {};
let msgCounter = 0;
function nextId(prefix) {
    return `${prefix}-${++msgCounter}`;
}
function renderToolCard(info) {
    const body = `🔧 \`${info.title}\` — ${info.status}`;
    mynahUI.updateChatAnswerWithMessageId(TAB_ID, info.messageId, {
        body,
        status: toolStatus(info.status),
    });
}
function ensureTextStream() {
    if (currentStreamType === "text" && currentMessageId)
        return;
    streamingBody = "";
    const id = nextId("text");
    dbg("new text stream:", id);
    currentMessageId = id;
    currentStreamType = "text";
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER_STREAM,
        messageId: id,
        body: "",
    });
}
// --- MynahUI ---
const mynahUI = new MynahUI({
    loadStyles: true,
    rootSelector: "#gissyphus",
    tabs: {
        [TAB_ID]: {
            isSelected: true,
            store: {
                tabTitle: "Gissyphus",
                promptInputPlaceholder: "Ask gissyphus…",
            },
        },
    },
    onChatPrompt(tabId, prompt) {
        if (tabId !== TAB_ID)
            return;
        dbg("onChatPrompt:", prompt.prompt?.slice(0, 80));
        sendPrompt(prompt);
    },
    onInBodyButtonClicked(_tabId, messageId, action) {
        dbg("button clicked:", messageId, action.id);
        const resolve = pendingPermissions.get(messageId);
        if (resolve) {
            pendingPermissions.delete(messageId);
            resolve({ outcome: { outcome: "selected", optionId: action.id } });
        }
        else {
            dbgWarn("no pending permission for messageId:", messageId);
        }
    },
});
// --- ACP Client ---
const pendingPermissions = new Map();
const client = {
    async requestPermission(params) {
        dbg("requestPermission:", params.toolCall.title, "options:", params.options.length);
        const msgId = nextId("perm");
        const buttons = params.options.map((opt) => ({
            id: opt.optionId,
            text: opt.name,
            status: (opt.kind.startsWith("allow") ? "success" : "error"),
            keepCardAfterClick: false,
        }));
        mynahUI.addChatItem(TAB_ID, {
            type: ChatItemType.ANSWER,
            messageId: msgId,
            body: `**Permission requested:** ${params.toolCall.title ?? "Tool call"}`,
            buttons,
        });
        currentMessageId = null;
        currentStreamType = null;
        return new Promise((resolve) => {
            pendingPermissions.set(msgId, resolve);
        });
    },
    async sessionUpdate(params) {
        const update = params.update;
        dbg("sessionUpdate:", update.sessionUpdate);
        switch (update.sessionUpdate) {
            case "agent_message_chunk":
                if (update.content.type === "text") {
                    ensureTextStream();
                    streamingBody += update.content.text;
                    mynahUI.updateLastChatAnswer(TAB_ID, {
                        body: streamingBody,
                    });
                }
                break;
            case "tool_call": {
                const tc = update;
                dbg("tool_call:", tc.toolCallId, tc.title, tc.status);
                const existing = toolCalls[tc.toolCallId];
                if (existing) {
                    existing.title = tc.title;
                    if (tc.status)
                        existing.status = tc.status;
                    renderToolCard(existing);
                }
                else {
                    const id = nextId("tool");
                    const info = {
                        messageId: id,
                        title: tc.title,
                        status: tc.status ?? "pending",
                    };
                    toolCalls[tc.toolCallId] = info;
                    currentMessageId = id;
                    currentStreamType = "tool";
                    mynahUI.addChatItem(TAB_ID, {
                        type: ChatItemType.ANSWER_STREAM,
                        messageId: id,
                        body: `🔧 \`${info.title}\` — ${info.status}`,
                        status: toolStatus(info.status),
                    });
                }
                break;
            }
            case "tool_call_update": {
                const tcu = update;
                dbg("tool_call_update:", tcu.toolCallId, tcu.status);
                const info = toolCalls[tcu.toolCallId];
                if (info) {
                    // Merge partial update — preserve previous title/status if omitted.
                    if (tcu.title != null)
                        info.title = tcu.title;
                    if (tcu.status != null)
                        info.status = tcu.status;
                    renderToolCard(info);
                }
                else {
                    dbgWarn("tool_call_update for unknown toolCallId:", tcu.toolCallId);
                }
                break;
            }
            default:
                dbg("unhandled sessionUpdate:", update.sessionUpdate);
        }
    },
};
function toolStatus(s) {
    switch (s) {
        case "completed":
            return "success";
        case "failed":
            return "error";
        case "in_progress":
            return "info";
        default:
            return undefined;
    }
}
// --- postMessage stream: parent ↔ iframe ---
function parentStream() {
    const readable = new ReadableStream({
        start(controller) {
            window.addEventListener("message", (e) => {
                if (e.data?.type === "acp-to-iframe") {
                    controller.enqueue(e.data.msg);
                }
            });
        },
    });
    const writable = new WritableStream({
        write(msg) {
            window.parent.postMessage({ type: "acp-from-iframe", msg }, "*");
        },
    });
    return { readable, writable };
}
// --- Connect ---
async function connect() {
    dbg("connecting via postMessage bridge...");
    const stream = parentStream();
    connection = new ClientSideConnection(() => client, stream);
    dbg("initializing ACP...");
    const initResult = await connection.initialize({
        protocolVersion: PROTOCOL_VERSION,
        clientCapabilities: {},
    });
    dbg("initialized, protocol v" + initResult.protocolVersion);
    const sessionResult = await connection.newSession({
        cwd: ".",
        mcpServers: [],
    });
    sessionId = sessionResult.sessionId;
    dbg("session:", sessionId);
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER,
        body: `Connected. How can I help?`,
    });
}
async function sendPrompt(prompt) {
    if (!connection || !sessionId || promptPending) {
        dbgWarn("sendPrompt blocked:", { connection: !!connection, sessionId, promptPending });
        return;
    }
    promptPending = true;
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.PROMPT,
        body: prompt.prompt ?? "",
    });
    streamingBody = "";
    const id = nextId("text");
    currentMessageId = id;
    currentStreamType = "text";
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER_STREAM,
        messageId: id,
        body: "",
    });
    try {
        const result = await connection.prompt({
            sessionId,
            prompt: [{ type: "text", text: prompt.prompt ?? "" }],
        });
        dbg("prompt done:", result.stopReason);
        if (currentMessageId) {
            mynahUI.endMessageStream(TAB_ID, currentMessageId, {
                body: result.stopReason === "cancelled" ? "*Cancelled*" : undefined,
            });
        }
    }
    catch (err) {
        console.error("[chat] prompt error:", err);
        mynahUI.addChatItem(TAB_ID, {
            type: ChatItemType.ANSWER,
            status: "error",
            body: `Error: ${err}`,
        });
    }
    finally {
        // Agents sometimes stop updating tool calls before marking them final.
        // If the turn ended cleanly, treat any non-terminal tool card as completed.
        for (const info of Object.values(toolCalls)) {
            if (info.status !== "completed" && info.status !== "failed") {
                info.status = "completed";
                renderToolCard(info);
            }
        }
        currentMessageId = null;
        currentStreamType = null;
        promptPending = false;
    }
}
// Signal to parent that iframe is ready
window.parent.postMessage({ type: "chat-ready" }, "*");
// Listen for injected prompts from parent (e.g., scope selection)
window.addEventListener("message", (e) => {
    if (e.data?.type === "inject-prompt" && e.data.text) {
        dbg("inject-prompt:", e.data.text.slice(0, 80));
        sendPrompt({ prompt: e.data.text });
    }
});
connect().catch((err) => {
    console.error("[chat] connect() failed:", err);
    mynahUI.addChatItem(TAB_ID, {
        type: ChatItemType.ANSWER,
        status: "error",
        body: `Failed to connect: ${err.message}`,
    });
});
